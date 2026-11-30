use crate::types::{OverseerError, OverseerNode, OverseerValue};
use chrono::{DateTime, Local, Utc};
use nom::{
    branch::alt,
    bytes::complete::{tag, take_while, take_while1},
    character::complete::{char, multispace0},
    combinator::{map, opt, peek},
    multi::many0,
    sequence::{delimited, pair, preceded, tuple},
    IResult,
};
/// What the clock is called in the dependency graph. Not a name any node can carry.
pub const CLOCK: &str = "@clock";
/// Where a press reads the entry it has taken away - see `FormulaEvaluator::keep_the_pressed_entry`.
/// Not a name any node can carry either, so no path the resolver builds starts with it.
pub const PRESSED_ENTRY: &str = "@pressed";

use std::cell::RefCell;
use std::collections::HashSet;

/// The child one step of a formula path names: `note`, or `note#1` for the second sibling of
/// that name, as in an address - see `addressing::split_step`.
trait FindStep<'a>: Iterator<Item = &'a OverseerNode> + Sized {
    fn find_step(self, segment: &str) -> Option<&'a OverseerNode> {
        let (name, which) = crate::addressing::split_step(segment);
        self.filter(|c| c.name == name).nth(which)
    }
}

impl<'a, I: Iterator<Item = &'a OverseerNode>> FindStep<'a> for I {}

/// A step as a path of names writes it, `note` for the first of that name and `note#1` for the
/// second - so a read through `note#1` is recorded against the node it reached.
fn step_name(segment: &str) -> String {
    match crate::addressing::split_step(segment) {
        (name, 0) => name.to_string(),
        (name, which) => format!("{}#{}", name, which),
    }
}

// Debug logging macro for evaluator
macro_rules! debug_evaluator {
    ($($arg:tt)*) => {
        #[cfg(feature = "debug-evaluator")]
        println!($($arg)*);
    };
}

/// A value bound in lambda evaluation: either a node reference or a value
#[derive(Debug, Clone)]
pub enum BoundValue<'a> {
    /// A node, and the path of the list it is an entry of when a method chain handed it to a
    /// lambda: what is read through it is then recorded as read of every entry of that list -
    /// see `dependencies::note_read_of_every_entry`.
    Node(&'a OverseerNode, Option<std::rc::Rc<[String]>>),
    Value(OverseerValue),
}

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

/// Context for formula evaluation, tracking current position in document tree
#[derive(Debug, Clone)]
pub struct EvaluationContext<'a> {
    pub current_node: &'a OverseerNode,
    pub parent_node: Option<&'a OverseerNode>,
    pub document_root: &'a [OverseerNode],
    pub node_path: Vec<String>, // Path from root to current node for debugging
    pub var_bindings: std::collections::HashMap<String, BoundValue<'a>>, // lambda variables
}

thread_local! {
    /// See `FormulaEvaluator::circles_cut`.
    static CIRCLES_CUT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// See `FormulaEvaluator::doubts`.
    static DOUBTS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static DOUBTS_SAID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// See `FormulaEvaluator::keep_the_pressed_entry`: where the entry stood, and the entry.
    static PRESSED_TAKEN: RefCell<Option<(Vec<String>, Box<OverseerNode>)>> = const { RefCell::new(None) };
}

/// The press an entry taken away is kept for - see `FormulaEvaluator::keep_the_pressed_entry`.
/// Gives back what an outer press kept, if there is one, when it goes.
pub struct PressScope {
    outer: Option<(Vec<String>, Box<OverseerNode>)>,
}

impl Drop for PressScope {
    fn drop(&mut self) {
        let outer = self.outer.take();
        PRESSED_TAKEN.with(|cell| *cell.borrow_mut() = outer);
    }
}

/// The clock held still - see `FormulaEvaluator::pin_the_clock`. Let go when dropped, by the pin
/// that took the reading and by no other.
pub struct ClockPin {
    owned: bool,
    /// The disk is asked once per path for the same piece of work - see `bases::pin_the_disk`.
    _disk: crate::bases::DiskPin,
}

impl Drop for ClockPin {
    fn drop(&mut self) {
        if self.owned {
            FormulaEvaluator::set_time_override(None);
        }
    }
}

/// The document a pass reads from - see `FormulaEvaluator::with_pass_root`.
struct PassRoot {
    root: *const OverseerNode,
    len: usize,
    paths: Option<std::collections::HashMap<usize, Vec<String>>>,
    /// What names its nodes bear - see `may_be_found_below`.
    names: NameSets,
    /// The same for each frame its boundaries handed out, by the frame's top.
    frame_names: std::collections::HashMap<(usize, usize), NameSets>,
    /// Where the nodes mounts brought in are - see `Boundary`.
    boundaries: Option<Vec<Boundary>>,
}

/// The names a search going down through a document could find, gathered once for a pass - see
/// `FormulaEvaluator::may_be_found_below`.
#[derive(Default)]
struct NameSets {
    /// The name of every node outside the contexts.
    all: Option<std::collections::HashSet<String>>,
    /// The same, for what is under each node a bare name was looked for below, by its pointer.
    below: std::collections::HashMap<usize, std::collections::HashSet<String>>,
}

/// A node a mount brought in from another file, as the pass's document has it.
///
/// Its formulas are that file's, and are worked out in it: `/tracker_v2/standing`, a name above
/// the mounted node, the file's own mount of the food catalogue - none of them is in the host. So
/// a formula of anything at or under `at` is worked out in the `Frame` of the file instead, at
/// the same place there. Only the contexts come from the host, the frame having the host's
/// copies of them at the mount after its own top - see `FrameRoots`.
struct Boundary {
    /// The host's path to the node: the mount's, and the node's name.
    at: Vec<String>,
    /// Where the node is in its own file.
    source: Vec<String>,
    /// The file, by the name the mount keeps for it.
    file: String,
    /// How it and the files its own mounts read stood when the mount read it.
    stamp: String,
    /// The contexts the host has at the mount, the nearest of each name.
    copies: Vec<OverseerNode>,
    /// The frame, once a formula has asked for it - or `None` within, when there is none. Held
    /// here as well as in `FRAMES`, so it lives as long as the pass that reads it, whatever
    /// `FRAMES` lets go of meanwhile.
    frame: Option<Option<std::sync::Arc<FrameRoots>>>,
}

/// A mounted file's document as worked out on its own, and after its top the contexts its host
/// has at the mount - what a mounted node's formulas are worked out in. See `Boundary`, and
/// `FrameRoots` for how it holds them.
struct Frame {
    file: String,
    stamp: String,
    copies: Vec<OverseerNode>,
    roots: std::sync::Arc<FrameRoots>,
    /// About how many bytes it holds, for the server's memory report: worked out when the report
    /// first asks rather than as the frame is made, which is in the middle of a pass.
    bytes: std::sync::OnceLock<usize>,
}

/// Every frame made, kept while the reading of the mounted file it was made from is held - see
/// `FormulaEvaluator::frame`.
///
/// One for the whole process. Each thread kept its own, until its file changed: a frame was a copy
/// of the whole mounted document then, so every thread of the server's pool that had worked out a host
/// went on holding its copies of what the host mounted - 112 MB a thread for the body weight
/// tracker, which mounts the food tracker's days - named by no figure of the memory line.
static FRAMES: std::sync::Mutex<Vec<Frame>> = std::sync::Mutex::new(Vec::new());

/// What a frame's formulas are worked out in: the mounted file's top, and beside it the host's
/// copies of the contexts it has at the mount, looked through after the top - see
/// `FormulaEvaluator::copies_beside`.
///
/// The top is the very reading the mounted files' cache holds, shared rather than copied: a copy
/// of the whole mounted document for the sake of a few contexts after its top held the body
/// weight tracker's food days twice, 65 MB more. Only when another frame already shares the same
/// reading with other copies is the top a copy of it, with the copies after it and none beside:
/// a frame's copies are found by the top they stand beside, which must say which they are.
struct FrameRoots {
    top: std::sync::Arc<Vec<OverseerNode>>,
    copies: Vec<OverseerNode>,
    /// Whether the top is the cache's reading rather than a copy of it.
    shares: bool,
}

/// Every frame sharing a reading of the mounted files' cache, while anything holds it - so that no
/// two of them with other copies share one, and `copies_beside` cannot take one's for the other's.
static SHARING: std::sync::Mutex<Vec<std::sync::Weak<FrameRoots>>> = std::sync::Mutex::new(Vec::new());

thread_local! {
    /// The frames that share a reading, which this thread's pass has handed out - where
    /// `copies_beside` finds the copies beside a top. Let go of with the pass root, which holds
    /// the same frames in its boundaries.
    static SHARED_IN_PASS: RefCell<Vec<std::sync::Arc<FrameRoots>>> = const { RefCell::new(Vec::new()) };
    /// Whether `SHARED_IN_PASS` holds any, asked first: most passes hand out no frame at all.
    static ANY_SHARED_IN_PASS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// Several threads' passes read the same frame at once, through references the lock does not
// cover - which is sound only while a node has no interior mutability.
const _: fn() = || {
    fn shared_between_threads<T: Sync>() {}
    shared_between_threads::<OverseerNode>();
};

thread_local! {
    /// See `FormulaEvaluator::with_pass_root`.
    static PASS_ROOT: RefCell<Option<PassRoot>> = const { RefCell::new(None) };
}

/// The name an entry of a part not read is bound to while a field's formula is worked out for it
/// - see `FormulaEvaluator::vocabulary_reading`. No name a document can write.
const ENTRY: &str = "__entry";

/// How a field a vocabulary reads is had for an entry in a part not read - see
/// `FormulaEvaluator::vocabulary_reading`.
#[derive(Debug, Clone)]
pub enum VocabularyReading {
    /// From the summaries, as the entry writes it.
    Written,
    /// Worked out for each entry by `lambda`, from the fields `beside` it, summarised.
    Worked { lambda: FormulaExpression, beside: Vec<String> },
}

/// Represents a parsed formula expression
#[derive(Debug, Clone)]
pub enum FormulaExpression {
    Number(f64),
    StringLiteral(String),
    BooleanLiteral(bool),
    FieldReference(String),
    PathReference(Vec<String>), // e.g., ["..","field"] for ../field
    PathParam {
        path: Vec<String>,
        param: String,
    },
    // Lambda literal and method chaining for list pipelines
    Lambda {
        params: Vec<String>,
        body: Box<FormulaExpression>,
    },
    MethodChain {
        base: Box<FormulaExpression>,
        calls: Vec<MethodCall>,
    },
    UnaryOp {
        operator: UnaryOperator,
        expr: Box<FormulaExpression>,
    },
    BinaryOp {
        left: Box<FormulaExpression>,
        operator: BinaryOperator,
        right: Box<FormulaExpression>,
    },
    FunctionCall {
        name: String,
        args: Vec<FormulaExpression>,
    },
    Conditional {
        condition: Box<FormulaExpression>,
        then_branch: Box<FormulaExpression>,
        else_branch: Box<FormulaExpression>,
    },
    // Follow a child path from an expression that resolves to a node, e.g., expr/child/grand
    PathFollow {
        base: Box<FormulaExpression>,
        segments: Vec<String>,
    },
}

#[derive(Debug, Clone)]
pub struct MethodCall {
    pub name: String,
    pub args: Vec<FormulaExpression>,
}

#[derive(Debug, Clone)]
pub enum BinaryOperator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
    // Added comparisons (step 4.1)
    Equal,
    NotEqual,
    LessThan,
    LessThanOrEqual,
    GreaterThan,
    GreaterThanOrEqual,
    // Boolean logic
    And,
    Or,
}

#[derive(Debug, Clone)]
pub enum UnaryOperator {
    Not,
    Negate,
}

/// Formula evaluator - handles parsing and evaluation of $(expression) formulas
pub struct FormulaEvaluator;

impl FormulaEvaluator {
    // Thread-local time override used by time-based functions during evaluation
    thread_local! {
        static TIME_OVERRIDE_UTC: std::cell::RefCell<Option<DateTime<Utc>>> = const { std::cell::RefCell::new(None) };
    }

    // Thread-local evaluation guard to detect cycles; stores keys like "path1/path2|formula"
    thread_local! {
    static EVAL_GUARD: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    }

    pub fn set_time_override(dt: Option<DateTime<Utc>>) {
        Self::TIME_OVERRIDE_UTC.with(|cell| {
            *cell.borrow_mut() = dt;
        });
    }

    pub fn get_time_override() -> Option<DateTime<Utc>> {
        Self::TIME_OVERRIDE_UTC.with(|cell| cell.borrow().clone())
    }

    /// Opens a press, for `keep_the_pressed_entry` to keep an entry for until it is over.
    pub fn press_scope() -> PressScope {
        PressScope { outer: PRESSED_TAKEN.with(|cell| cell.borrow_mut().take()) }
    }

    /// Keeps the entry a press's button is in, as it was, when an action of the press takes it
    /// away - `path` is where it stood.
    ///
    /// Each action of a press works out its arguments when its turn comes, from the button's
    /// address, and that address runs through the entry. Once the entry was gone, `../added` in
    /// the bucket lists' trash button - three removes, one per list - found nothing, and the whole
    /// press was refused; with an entry after it, that one stood at the address in its place and
    /// was read instead. The rest of the press reads the entry from here, through the address
    /// `pressed_address` gives; writes and absolute paths go on to the document as before. The
    /// first entry kept stays for the press: nothing after it can take away the button again.
    pub fn keep_the_pressed_entry(path: Vec<String>, entry: OverseerNode) {
        PRESSED_TAKEN.with(|cell| {
            let mut kept = cell.borrow_mut();
            if kept.is_none() {
                *kept = Some((path, Box::new(entry)));
            }
        });
    }

    /// Where the press reads a node at `path`, when `path` runs through the entry it took away.
    pub fn pressed_address(path: &[String]) -> Option<Vec<String>> {
        PRESSED_TAKEN.with(|cell| {
            let kept = cell.borrow();
            let (stood, _) = kept.as_ref()?;
            if !path.starts_with(stood) {
                return None;
            }
            let mut address = vec![PRESSED_ENTRY.to_string()];
            address.extend_from_slice(&path[stood.len()..]);
            Some(address)
        })
    }

    /// The entry the press took away, for a path starting at `PRESSED_ENTRY`.
    fn the_pressed_entry<'a>() -> Option<&'a OverseerNode> {
        // The entry is boxed and stays where it is until the press is over, and nothing outside
        // a press is given an address starting at `PRESSED_ENTRY`, so what is read from it is
        // done with before it goes.
        PRESSED_TAKEN.with(|cell| cell.borrow().as_ref().map(|(_, entry)| unsafe { &*(entry.as_ref() as *const OverseerNode) }))
    }

    /// Read the clock once, and have every `now()` answer with that reading until the pin goes.
    ///
    /// Each call used to read it afresh, so a minute could turn over halfway through working a
    /// document out, and two values in one answer disagreed about when it was: a rule's minutes
    /// since it was last done read one number and the task it opened another. Held at the start of
    /// every piece of work - a resolve, an open, a press, a write - so everything one answer says
    /// was worked out at one moment. Nested pins leave the outer one's reading alone, and a clock
    /// a test has set stays the test's.
    pub fn pin_the_clock() -> ClockPin {
        if Self::get_time_override().is_some() {
            return ClockPin { owned: false, _disk: crate::bases::pin_the_disk() };
        }
        Self::set_time_override(Some(Utc::now()));
        ClockPin { owned: true, _disk: crate::bases::pin_the_disk() }
    }

    /// What time it is for the work in hand - the pinned reading when there is one - without it
    /// counting as a formula reading the clock. For the machinery that decides what to work out
    /// again, which is not itself worked out.
    pub fn pinned_now() -> DateTime<Utc> {
        Self::get_time_override().unwrap_or_else(Utc::now)
    }

    /// The clock, read the way a field is.
    ///
    /// Every function that asks what time it is asks through here, so a value that depends on the
    /// hour says so in the graph exactly as one depending on a field does. That is what lets a
    /// document be told apart from one whose answers cannot go stale while nothing changes: an
    /// open list of tasks reads the clock on every row, a shopping list never does.
    pub fn now_utc() -> DateTime<Utc> {
        crate::dependencies::note_read(&[CLOCK.to_string()]);
        match Self::get_time_override() {
            Some(pinned) => pinned,
            None => Utc::now(),
        }
    }

    fn guard_key(path: &[String], formula: &str) -> String {
        let mut s = String::new();
        for (i, seg) in path.iter().enumerate() {
            if i > 0 {
                s.push('/');
            }
            s.push_str(seg);
        }
        s.push('|');
        s.push_str(formula);
        s
    }
    /// Evaluate a list-source expression used for plots, returning the base path and filtered items (nodes).
    /// Supported forms:
    /// - Path only: /A/B or Rel/Path -> returns children of the container
    /// - Method chain with filter/find on a container: /A/B.filter(|x| ...), /A/B.find(key)
    ///   Map/reduce/aggregates are not supported here (return error).
    pub fn evaluate_list_source_nodes<'a>(
        expr_src: &str,
        context: &'a EvaluationContext,
    ) -> Result<(Vec<String>, Vec<&'a OverseerNode>), OverseerError> {
        let expr = match Self::parse_expression(expr_src) {
            Ok(e) => e,
            Err(_) => {
                return Err(OverseerError::FormulaError(
                    "invalid formula error".to_string(),
                ))
            }
        };

        // Resolve a base expression to (path, node)
        fn resolve_base<'a>(
            base: &FormulaExpression,
            ctx: &'a EvaluationContext,
        ) -> Option<(Vec<String>, &'a OverseerNode)> {
            match base {
                FormulaExpression::PathReference(path) => {
                    // Similar to resolve_path_to_node_any, but track the path vector as we go
                    if path.is_empty() {
                        return None;
                    }
                    if path[0] == "/" {
                        let segments = &path[1..];
                        if segments.is_empty() {
                            return None;
                        }
                        // Find nearest ancestor containing first seg, else treat as absolute root
                        let mut start = ctx.current_node;
                        let mut p: Vec<String> = ctx.node_path.clone();
                        let mut end = ctx.node_path.len();
                        let mut found = false;
                        while end > 0 {
                            if let Some(candidate) = FormulaEvaluator::resolve_path_to_node(
                                &ctx.node_path[..end].to_vec(),
                                ctx.document_root,
                            ) {
                                if candidate
                                    .get_accessible_children()
                                    .into_iter()
                                    .find_step(&segments[0]).is_some()
                                {
                                    start = candidate;
                                    p = ctx.node_path[..end].to_vec();
                                    found = true;
                                    break;
                                }
                            }
                            end -= 1;
                        }
                        let mut skip_first = false;
                        if !found {
                            if let Some(root_match) =
                                FormulaEvaluator::top_level(ctx.document_root).find_step(&segments[0])
                            {
                                start = root_match;
                                p = vec![segments[0].clone()];
                                skip_first = true;
                            }
                        }
                        let mut current = start;
                        let start_idx = if skip_first { 1 } else { 0 };
                        for seg in &segments[start_idx..] {
                            if let Some(next) = current
                                .get_accessible_children()
                                .into_iter()
                                .find_step(seg)
                            {
                                p.push(step_name(seg));
                                current = next;
                            } else {
                                return None;
                            }
                        }
                        Some((p, current))
                    } else if let Some((hops, idx)) = FormulaEvaluator::steps_up(path) {
                        // Parent hops, none for `./`
                        if ctx.node_path.len() < hops {
                            return None;
                        }
                        let mut p = ctx.node_path[..ctx.node_path.len() - hops].to_vec();
                        let mut current =
                            FormulaEvaluator::resolve_path_to_node(&p, ctx.document_root)?;
                        for seg in &path[idx..] {
                            if let Some(next) = current
                                .get_accessible_children()
                                .into_iter()
                                .find_step(seg)
                            {
                                p.push(step_name(seg));
                                current = next;
                            } else {
                                return None;
                            }
                        }
                        Some((p, current))
                    } else {
                        // Identifier-based from nearest ancestor
                        let mut end = ctx.node_path.len();
                        while end > 0 {
                            let anc_path = &ctx.node_path[..end];
                            if let Some(mut node) =
                                FormulaEvaluator::resolve_path_to_node(anc_path, ctx.document_root)
                            {
                                let mut p = anc_path.to_vec();
                                let mut ok = true;
                                for seg in path {
                                    if let Some(next) = node
                                        .get_accessible_children()
                                        .into_iter()
                                        .find_step(seg)
                                    {
                                        p.push(step_name(seg));
                                        node = next;
                                    } else {
                                        ok = false;
                                        break;
                                    }
                                }
                                if ok {
                                    return Some((p, node));
                                }
                            }
                            end -= 1;
                        }
                        None
                    }
                }
                FormulaExpression::FieldReference(name) => {
                    // Try bound var first
                    if let Some(BoundValue::Node(n, _)) = ctx.var_bindings.get(name) {
                        return Some((ctx.node_path.clone(), *n));
                    }
                    // Try children of current
                    if let Some(child) = ctx
                        .current_node
                        .get_accessible_children()
                        .into_iter()
                        .find(|c| &c.name == name)
                    {
                        let mut p = ctx.node_path.clone();
                        p.push(child.name.clone());
                        return Some((p, child));
                    }
                    None
                }
                _ => None,
            }
        }

        match &expr {
            FormulaExpression::PathReference(_) => {
                if let Some((p, base)) = resolve_base(&expr, context) {
                    // The list an aggregate runs over, recorded as a whole - a change to any
                    // entry has to reach whatever adds them up. See `dependencies`.
                    crate::dependencies::note_read(&p);
                    let items = base.get_accessible_children();
                    return Ok((p, items));
                }
                Err(OverseerError::FormulaError("Path not found".to_string()))
            }
            FormulaExpression::MethodChain { base, calls } => {
                let (base_path, base_node) = resolve_base(base, context).ok_or_else(|| {
                    OverseerError::FormulaError("Base path not found".to_string())
                })?;
                // The same again for the other way a chain reaches its list.
                crate::dependencies::note_read(&base_path);
                let mut list: Vec<&OverseerNode> = base_node.get_accessible_children();
                let current_container = base_node;
                for call in calls {
                    match call.name.as_str() {
                        "filter" => {
                            let lambda = call.args.get(0).ok_or_else(|| {
                                OverseerError::FormulaError("filter() requires 1 arg".to_string())
                            })?;
                            let mut out: Vec<&OverseerNode> = Vec::new();
                            for n in list.into_iter() {
                                let item_ctx = EvaluationContext::new_with_current_and_parent(
                                    n,
                                    Some(current_container),
                                    {
                                        let mut p = base_path.clone();
                                        p.push(n.name.clone());
                                        p
                                    },
                                    context.document_root,
                                );
                                let keep_bool =
                                    match Self::eval_lambda(lambda, None, Some(n), None, &item_ctx)
                                    {
                                        Ok(v) => Self::value_to_bool(&v).unwrap_or(false),
                                        Err(_) => false,
                                    };
                                if keep_bool {
                                    out.push(n);
                                }
                            }
                            list = out;
                        }
                        "find" => {
                            let key_val_expr = call.args.get(0).ok_or_else(|| {
                                OverseerError::FormulaError("find() requires 1 arg".to_string())
                            })?;
                            let key_field = if let Some(OverseerValue::String(k)) =
                                current_container.parameters.get("key")
                            {
                                k.clone()
                            } else {
                                return Err(OverseerError::ValidationError(
                                    "find() base does not declare a key parameter".to_string(),
                                ));
                            };
                            let mut found: Option<&OverseerNode> = None;
                            let target = Self::evaluate_expression(key_val_expr, context)?;
                            for n in list.into_iter() {
                                if let Some(ch) = Self::key_of(n, &key_field)
                                {
                                    if let Some(v) = Self::value_of_node(ch).as_ref()
                                    {
                                        if Self::compare_values(v, &target)
                                            .map(|o| o == std::cmp::Ordering::Equal)
                                            .unwrap_or(false)
                                        {
                                            found = Some(n);
                                            break;
                                        }
                                    }
                                }
                            }
                            list = match found {
                                Some(n) => {
                                    crate::resolver::note_reached(n);
                                    vec![n]
                                }
                                None => vec![],
                            };
                        }
                        other => {
                            return Err(OverseerError::FormulaError(format!(
                                "Unsupported method in source: {}",
                                other
                            )));
                        }
                    }
                }
                Ok((base_path, list))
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

    /// Parse a lambda once, for a caller about to apply it to every entry of a list - parsing it
    /// again per entry cost more than evaluating it.
    pub fn parse_lambda(lambda_src: &str) -> Result<FormulaExpression, OverseerError> {
        Self::parse_expression(lambda_src)
            .map_err(|_| OverseerError::FormulaError("invalid formula error".to_string()))
    }

    /// `evaluate_lambda_on_item`, for a lambda already parsed with `parse_lambda`.
    pub fn evaluate_parsed_lambda_on_item(
        expr: &FormulaExpression,
        context: &EvaluationContext,
        item_node: &OverseerNode,
    ) -> Result<OverseerValue, OverseerError> {
        Self::eval_lambda(expr, None, Some(item_node), None, context)
    }
    /// Helper: get effective parameter value preferring computed shadow
    /// Whether a field states a value of its own.
    ///
    /// Unset means no value at all, or one written as null - and only an unset field consults its
    /// `fallback`. A formula counts as stated, even one that works out to null: what it evaluates
    /// to is not the question, and asking it that way would make the answer depend on evaluation
    /// order, which is exactly what a fallback must not do.
    ///
    /// Deliberately answerable from the document alone. A dependency on a fallback exists only
    /// for an unset field, so knowing this without evaluating anything is what lets that
    /// dependency be worked out ahead of time.
    pub fn states_a_value(params: &crate::types::Params) -> bool {
        match params.get("value") {
            None => false,
            Some(OverseerValue::Null) => false,
            Some(_) => true,
        }
    }

    /// Whether a fallback actually produced something, as opposed to producing nothing or saying
    /// it could not. Nothing and a failure are the same answer to the field that asked.
    fn answered(value: &OverseerValue) -> bool {
        match value {
            OverseerValue::Null => false,
            OverseerValue::String(s) => s != "invalid formula error",
            _ => true,
        }
    }

    /// What an unset field reads: its fallback if that answered, otherwise its default.
    ///
    /// Returns `None` when neither has anything to offer, and the caller treats the field as the
    /// null it was written as.
    fn value_for_unset<'p>(
        params: &'p crate::types::Params,
    ) -> Option<&'p OverseerValue> {
        if let Some(fb) = params.get("_computed_fallback") {
            if Self::answered(fb) {
                return Some(fb);
            }
        } else if let Some(fb_raw) = params.get("fallback") {
            // A literal fallback needs no evaluating, so it is usable before any pass has run.
            if !matches!(fb_raw, OverseerValue::Formula(_)) && Self::answered(fb_raw) {
                return Some(fb_raw);
            }
        }
        if let Some(default) = params.get("_computed_default") {
            if Self::answered(default) {
                return Some(default);
            }
        } else if let Some(default_raw) = params.get("default") {
            if !matches!(default_raw, OverseerValue::Formula(_)) && Self::answered(default_raw) {
                return Some(default_raw);
            }
        }
        None
    }

    /// A parameter read by its name, the way a name on a node is read: before a child of the same
    /// name, unless the lookup is strict about that - see `lookup::Fallback::ParamBeforeChild`.
    /// The child is only looked for when something is watching, as it costs a walk of the
    /// children on every such read.
    fn param_before_child<'n>(node: &'n OverseerNode, name: &str) -> Option<&'n OverseerValue> {
        let value = Self::get_effective_param(&node.parameters, name)?;
        if crate::lookup::watched()
            && Self::accessible_child(node, name).is_some()
            && !crate::lookup::may(crate::lookup::Fallback::ParamBeforeChild, || {
                format!("{} on {}", name, node.name)
            })
        {
            return None;
        }
        Some(value)
    }

    fn get_effective_param<'p>(
        params: &'p crate::types::Params,
        key: &str,
    ) -> Option<&'p OverseerValue> {
        // Semantics: for 'value', prefer raw when it's not a Formula; if it's a Formula and no computed shadow yet,
        // return None so callers can decide to evaluate the raw formula in the correct context (avoids stale ordering).
        if key == "value" {
            if let Some(raw) = params.get("value") {
                // Unset, so what it reads is its fallback or its default - see `value_for_unset`.
                if matches!(raw, OverseerValue::Null) {
                    // Skipping a fallback or default nobody has worked out yet, for whatever
                    // comes after it - see `doubts`.
                    if Self::unworked(params) {
                        Self::doubt_about(|| "an unset value's fallback or default skipped".to_string());
                    }
                    if let Some(stood_in) = Self::value_for_unset(params) {
                        return Some(stood_in);
                    }
                    // Neither had anything; it is the null it was written as.
                    return Some(raw);
                } else if !matches!(raw, OverseerValue::Formula(_)) {
                    return Some(raw);
                }
            }
            if let Some(comp) = params.get("_computed_value") {
                return Some(comp);
            }
            // Do NOT return the raw Formula here; let callers evaluate it when needed - and they
            // do, as they can, which is not always where the value lives. See `doubts`.
            if let Some(OverseerValue::Formula(f)) = params.get("value") {
                let f = f.clone();
                Self::doubt_about(move || format!("value not worked out: {}", f.chars().take(60).collect::<String>()));
            }
            return None;
        } else {
            let shadow = format!("_computed_{}", key);
            if let Some(v) = params.get(&shadow) {
                return Some(v);
            }
            let raw = params.get(key);
            // The raw formula, for the caller to work out wherever it happens to be - see `doubts`.
            if let Some(OverseerValue::Formula(f)) = raw {
                let (k, f) = (key.to_string(), f.clone());
                Self::doubt_about(move || format!("parameter {} not worked out: {}", k, f.chars().take(50).collect::<String>()));
            }
            return raw;
        }
    }

    /// Compute a node's effective value, including evaluating fallback formulas when value is Null.
    pub fn get_effective_value_for_node(
        node: &OverseerNode,
        path: &[String],
        document_root: &[OverseerNode],
    ) -> Result<OverseerValue, OverseerError> {
        // Every read of another node's value arrives here with the path it was found at, whether
        // it was named absolutely, relatively, or as a bare name found on an ancestor. One hook
        // for all of them - see `dependencies`.
        crate::dependencies::note_read(path);
        // 1) Computed shadow takes precedence
        if let Some(comp) = node.parameters.get("_computed_value") {
            return Ok(comp.clone());
        }
        // 2) Raw value handling
        if let Some(raw) = node.parameters.get("value") {
            match raw {
                OverseerValue::Formula(f) => {
                    let ctx =
                        EvaluationContext::new_with_current(node, path.to_vec(), document_root);
                    // A formula that fails reads as the failure the resolver stores for it, not
                    // as an error that fails the reader too. Read on demand it used to be the
                    // second and read back from what a pass stored the first, and the two answer
                    // differently: `kj > 3350` fails outright on an error and is simply false on
                    // the stored text. So a value read before its source had been stored came out
                    // one way and was put right a pass later, and every link of a chain that
                    // started at a failing formula cost a pass of the whole document - the
                    // tracker's NutriScore block, whose template has no food to look up, was five.
                    // Come back round to itself, it reads as nothing - what a formula caught in a
                    // circle has always read as - and the pass knows to look again.
                    return Ok(Self::work_out_once(path, "value", || {
                        FormulaEvaluator::evaluate_formula(f, &ctx)
                    })
                    .unwrap_or(OverseerValue::Null));
                }
                OverseerValue::Null => {
                    // Unset, so the same order the readers use: whatever the fallback answered,
                    // then the default, then the null it was written as - each as the resolver
                    // stored it, or worked out here when it has not been yet.
                    //
                    // Worked out in that order, too. A literal default used to be taken before a
                    // fallback formula nobody had worked out yet was tried, so `portions`, stated
                    // nowhere and falling back to `grams / portion_weight`, read as its default 1
                    // until a pass had stored the fallback, and as the fallback afterwards. What
                    // read it was put right a pass later, and so was what read that.
                    for (declared, shadow) in
                        [("fallback", "_computed_fallback"), ("default", "_computed_default")]
                    {
                        let offered = match node.parameters.get(shadow) {
                            Some(stored) => Some(stored.clone()),
                            None => match node.parameters.get(declared) {
                                Some(OverseerValue::Formula(f)) => {
                                    Self::work_out_once(path, declared, || {
                                        let ctx = EvaluationContext::new_with_current(
                                            node,
                                            path.to_vec(),
                                            document_root,
                                        );
                                        FormulaEvaluator::evaluate_formula(f, &ctx)
                                    })
                                }
                                Some(literal) => Some(literal.clone()),
                                None => None,
                            },
                        };
                        if let Some(offered) = offered {
                            if Self::answered(&offered) {
                                return Ok(offered);
                            }
                        }
                    }
                    return Ok(OverseerValue::Null);
                }
                other => return Ok(other.clone()),
            }
        }
        // 3) No explicit value: if we have computed fallback, use it
        if let Some(fb) = node.parameters.get("_computed_fallback") {
            return Ok(fb.clone());
        }
        Ok(OverseerValue::Null)
    }

    /// Work out one of a node's formulas on demand, unless it is already being worked out.
    ///
    /// A read that finds a formula nobody has worked out works it out, and that read can lead
    /// back to where it started: `portions` falls back to `grams / portion_weight` and `grams` to
    /// `portions * portion_weight`, and when a record states neither, each asks the other. The
    /// second time round the answer is that there is none - so the fallback in progress is not
    /// answered, the default stands, and nothing is followed forever. A failure is stored as the
    /// text the resolver stores for it, and reads the same way.
    pub(crate) fn work_out_once(
        path: &[String],
        which: &'static str,
        work: impl FnOnce() -> Result<OverseerValue, OverseerError>,
    ) -> Option<OverseerValue> {
        thread_local! {
            static IN_FLIGHT: std::cell::RefCell<std::collections::HashSet<(String, &'static str)>> =
                std::cell::RefCell::new(std::collections::HashSet::new());
        }
        let key = (path.join("/"), which);
        let fresh = IN_FLIGHT.with(|f| f.borrow_mut().insert(key.clone()));
        if !fresh {
            CIRCLES_CUT.with(|c| c.set(c.get() + 1));
            Self::doubt_about(|| format!("circle at {}#{}", key.0, key.1));
            return None;
        }
        let outcome = work();
        IN_FLIGHT.with(|f| f.borrow_mut().remove(&key));
        Some(outcome.unwrap_or_else(|_| OverseerValue::String("invalid formula error".to_string())))
    }

    /// How many times a read has come back round to something already being worked out.
    ///
    /// Counted rather than flagged, so a caller can tell whether it happened during its own
    /// evaluation by comparing before and after - see the memo in `evaluate_formula`.
    fn circles_cut() -> u64 {
        CIRCLES_CUT.with(|c| c.get())
    }

    /// How many reads may have seen something other than what the pass will store.
    ///
    /// A pass whose reads all saw what it went on to store is finished: another would work out
    /// the same things from the same answers and move nothing - which is exactly what the second
    /// pass of every document did, at a third of the cost of opening it. So the resolver asks this
    /// instead of running one. A read is in doubt when it met a formula nobody had worked out and
    /// could not work it out where it lives - a parameter handed back as its raw formula, a value
    /// with nothing stored and no path to work it out at, a fallback skipped for its default - or
    /// when it came back round to something already being worked out. Erring towards doubt only
    /// costs the pass it would have cost anyway.
    pub fn doubts() -> u64 {
        DOUBTS.with(|d| d.get())
    }

    fn doubt() {
        DOUBTS.with(|d| d.set(d.get() + 1));
    }

    /// The same, saying what, when profiling - see `take_doubts_said`.
    fn doubt_about(what: impl FnOnce() -> String) {
        Self::doubt();
        if crate::resolver::profile_enabled() {
            DOUBTS_SAID.with(|d| d.borrow_mut().push(what()));
        }
    }

    /// What the doubts since the last call were about, when profiling.
    pub fn take_doubts_said() -> Vec<String> {
        DOUBTS_SAID.with(|d| std::mem::take(&mut *d.borrow_mut()))
    }

    /// Whether reading this node's value means working something out that has not been yet.
    fn unworked(params: &crate::types::Params) -> bool {
        match params.get("value") {
            Some(OverseerValue::Formula(_)) => !params.contains_key("_computed_value"),
            Some(OverseerValue::Null) => [("fallback", "_computed_fallback"), ("default", "_computed_default")]
                .iter()
                .any(|(declared, shadow)| {
                    matches!(params.get(*declared), Some(OverseerValue::Formula(_)))
                        && !params.contains_key(*shadow)
                }),
            _ => false,
        }
    }

    /// The document a pass reads from, while it does. See `value_of_node`.
    ///
    /// Held as a pointer because a list's entries are handed to a lambda and to `sum` as bare
    /// nodes, far from any context that knows the document. Set by the resolver around a pass,
    /// for exactly as long as the snapshot it points into lives, and nowhere else.
    fn with_pass_root<R>(f: impl FnOnce(&mut Option<PassRoot>) -> R) -> R {
        PASS_ROOT.with(|cell| f(&mut cell.borrow_mut()))
    }

    /// Say which document the pass about to run reads from. `end_pass_memo` forgets it.
    ///
    /// By pointer, because it is the document being written: a reference held for the pass would
    /// be one into what the pass writes between the nodes it works out.
    pub fn begin_pass_over(root: *const [OverseerNode]) {
        Self::begin_pass_memo();
        Self::forget_pass_root();
        Self::with_pass_root(|slot| {
            *slot = Some(PassRoot {
                root: root as *const OverseerNode,
                len: root.len(),
                paths: None,
                names: NameSets::default(),
                frame_names: Default::default(),
                boundaries: None,
            })
        });
        Self::let_go_of_stale_frames(false);
    }

    /// Work out `read` with `root` as the document a node reached without its path is found in,
    /// when no pass has one: an action's formulas, read between its writes.
    ///
    /// Without it a field nobody had worked out yet read as nothing when reached that way - a
    /// square's own fields are worked out only where they are read, and a press writing
    /// `$(Days.at("2026-10-27")/twice)` wrote 0 where a formula of the document had 3000. `root`
    /// is borrowed for as long as `read` runs, so nothing writes it while the pointer is held,
    /// and the pointer is let go of before the borrow ends, a panic included. Only the root is
    /// set, not the memo: what an action reads changes between its steps.
    pub fn reading<R>(root: &[OverseerNode], read: impl FnOnce() -> R) -> R {
        struct LetGo;
        impl Drop for LetGo {
            fn drop(&mut self) {
                FormulaEvaluator::forget_pass_root();
            }
        }
        let set = Self::with_pass_root_if_free(|slot| {
            if slot.is_some() {
                return false;
            }
            *slot = Some(PassRoot {
                root: root.as_ptr(),
                len: root.len(),
                paths: None,
                names: NameSets::default(),
                frame_names: Default::default(),
                boundaries: None,
            });
            true
        })
        .unwrap_or(false);
        let _let_go = set.then_some(LetGo);
        read()
    }

    /// Where a formula at `path` in `root` is to be worked out: in the frame of the mounted file
    /// it is in, at its place there - see `Boundary`. `None` when it is the pass's document's own,
    /// or the root is not the pass's document.
    fn in_its_own_document(path: &[String], root: &[OverseerNode]) -> Option<(&'static [OverseerNode], Vec<String>)> {
        Self::with_pass_root_if_free(|slot| {
            let held = slot.as_mut()?;
            if held.root != root.as_ptr() || held.len != root.len() {
                return None;
            }
            // SAFETY: as in `path_in_pass` - the pass's document, read while nothing writes it.
            let whole: &[OverseerNode] = unsafe { std::slice::from_raw_parts(held.root, held.len) };
            let boundaries = held.boundaries.get_or_insert_with(|| Self::boundaries_in(whole));
            let boundary = boundaries
                .iter_mut()
                .filter(|b| path.len() >= b.at.len() && path[..b.at.len()] == b.at[..])
                .max_by_key(|b| b.at.len())?;
            let made = boundary.frame.is_none();
            let frame = boundary
                .frame
                .get_or_insert_with(|| Self::frame(&boundary.file, &boundary.stamp, boundary.copies.clone()))
                .as_ref()?;
            // Once a pass for each boundary, the boundaries being the pass root's: a context is
            // made here for every node worked out, and most are made in a frame already known.
            if made && frame.shares {
                SHARED_IN_PASS.with(|held| {
                    let mut held = held.borrow_mut();
                    if !held.iter().any(|f| std::sync::Arc::ptr_eq(f, frame)) {
                        held.push(frame.clone());
                    }
                });
                ANY_SHARED_IN_PASS.set(true);
            }
            // SAFETY: the frame is held by the boundary, which the pass root holds, and holds the
            // reading its top is - which the mounted files' cache may let go of meanwhile, but not
            // free. The pass root is only let go of as a pass ends or the next begins - when no
            // context made while it was set is left.
            let frame: &'static [OverseerNode] = unsafe { std::slice::from_raw_parts(frame.top.as_ptr(), frame.top.len()) };
            let mut own = boundary.source.clone();
            own.extend_from_slice(&path[boundary.at.len()..]);
            Some((frame, own))
        })?
    }

    /// The document a node of `root` is in: for one a mount brought in, the frame of the file it
    /// came from - see `Boundary` - and otherwise `root` itself, as it is outside a pass too.
    fn document_of<'a>(node: &OverseerNode, root: &'a [OverseerNode]) -> &'a [OverseerNode] {
        Self::path_in_pass(node)
            .filter(|(pass_root, _)| pass_root.as_ptr() == root.as_ptr())
            .and_then(|(pass_root, path)| Self::in_its_own_document(&path, pass_root))
            .map_or(root, |(frame, _)| frame)
    }

    /// Whether `root` is the document the pass reads - false outside a pass.
    fn is_the_pass_root(root: &[OverseerNode]) -> bool {
        Self::with_pass_root_if_free(|slot| {
            slot.as_ref().is_some_and(|held| held.root == root.as_ptr() && held.len == root.len())
        })
        .unwrap_or(false)
    }

    /// The same as `with_pass_root`, or `None` while something further up the stack holds it.
    fn with_pass_root_if_free<R>(f: impl FnOnce(&mut Option<PassRoot>) -> R) -> Option<R> {
        PASS_ROOT.with(|cell| cell.try_borrow_mut().ok().map(|mut slot| f(&mut slot)))
    }

    /// Every node a mount brought in from a file, named as the resolver names it.
    fn boundaries_in(root: &[OverseerNode]) -> Vec<Boundary> {
        fn text(node: &OverseerNode, key: &str) -> Option<String> {
            match node.parameters.get(key) {
                Some(OverseerValue::String(s)) => Some(s.clone()),
                _ => None,
            }
        }
        fn walk(
            nodes: &[OverseerNode],
            trail: &mut Vec<String>,
            level: &mut crate::addressing::Level,
            copies: &[OverseerNode],
            top: bool,
            out: &mut Vec<Boundary>,
        ) {
            for n in nodes {
                if crate::resolver::not_worked_out(n) || crate::contexts::is_context(n) {
                    continue;
                }
                if !top && crate::addressing::is_wrapper(n) {
                    walk(&n.children, trail, level, copies, false, out);
                    continue;
                }
                let step = if top { n.name.clone() } else { level.segment(&n.name) };
                // Named all the same, for the numbering of the names after it.
                if !mounts_any(std::slice::from_ref(n)) {
                    continue;
                }
                trail.push(step);
                let mut seen = copies.to_vec();
                for copy in n.children.iter().filter(|c| crate::contexts::is_copy(c)) {
                    seen.retain(|c| c.name != copy.name);
                    seen.push(copy.clone());
                }
                if n.node_type == "mount" {
                    if let (Some(file), Some(stamp), Some(brought)) = (
                        text(n, crate::actions::MOUNT_FILE),
                        text(n, crate::actions::MOUNT_STAMP),
                        n.children.first(),
                    ) {
                        let mut at = trail.clone();
                        at.push(brought.name.clone());
                        let source = match text(n, crate::actions::MOUNT_PATH) {
                            Some(p) if !p.is_empty() => p.split('/').map(str::to_string).collect(),
                            _ => vec![brought.name.clone()],
                        };
                        let reading = crate::actions::ActionExecutor::mounted_reading(&file).map_or(0, |(r, _)| r);
                        let stamp = format!(
                            "{}|{}|{}",
                            stamp,
                            text(n, crate::actions::MOUNT_WITHIN).unwrap_or_default(),
                            reading
                        );
                        out.push(Boundary { at, source, file, stamp, copies: seen, frame: None });
                    }
                    // What it brought in is that file's, whose own mounts are worked out in it.
                } else {
                    walk(&n.children, trail, &mut crate::addressing::Level::default(), &seen, false, out);
                }
                trail.pop();
            }
        }
        // Only what holds a mount of a file is walked into: the walk names what it walks.
        fn mounts_any(nodes: &[OverseerNode]) -> bool {
            nodes.iter().any(|n| {
                (n.node_type == "mount" && n.parameters.contains_key(crate::actions::MOUNT_FILE)) || mounts_any(&n.children)
            })
        }
        let mut out = Vec::new();
        if mounts_any(root) {
            let top: Vec<OverseerNode> = root.iter().filter(|n| crate::contexts::is_copy(n)).cloned().collect();
            walk(root, &mut Vec::new(), &mut crate::addressing::Level::default(), &top, true, &mut out);
        }
        out
    }

    /// Of the entries a document's reads reached past a window, those of lists mounts brought in:
    /// each as its list is named in its own file, and the files to read again for them.
    pub fn reached_in_mounts(
        nodes: &[OverseerNode],
        reached: &[(String, String)],
    ) -> (Vec<(String, String)>, Vec<String>) {
        let boundaries = Self::boundaries_in(nodes);
        let mut theirs = Vec::new();
        let mut files: Vec<String> = Vec::new();
        for (list, entry) in reached {
            let steps: Vec<String> = list.split('/').map(str::to_string).collect();
            let Some(boundary) = boundaries
                .iter()
                .filter(|b| steps.len() >= b.at.len() && steps[..b.at.len()] == b.at[..])
                .max_by_key(|b| b.at.len())
            else {
                // A mounted calendar's days are made while its own file is worked out, so a day
                // it keeps as written is marked with the calendar's place in that file, not the
                // host's. Such an entry is already named as its file names it; the file is read
                // again holding it all the same.
                let own_file = boundaries
                    .iter()
                    .filter(|b| steps.len() >= b.source.len() && steps[..b.source.len()] == b.source[..])
                    .max_by_key(|b| b.source.len());
                if let Some(boundary) = own_file {
                    if !files.contains(&boundary.file) {
                        files.push(boundary.file.clone());
                    }
                }
                continue;
            };
            let mut own = boundary.source.clone();
            own.extend_from_slice(&steps[boundary.at.len()..]);
            theirs.push((own.join("/"), entry.clone()));
            if !files.contains(&boundary.file) {
                files.push(boundary.file.clone());
            }
        }
        (theirs, files)
    }

    /// The frame of a mounted file as the mount read it, with these contexts of the host's - made
    /// the first time any thread asks for it, and kept. `None` when the file is no longer held as
    /// it was read, as when it changed since: the formula is worked out in the host then, as it
    /// always was, and the next reading of the host reads the file again.
    fn frame(file: &str, stamp: &str, copies: Vec<OverseerNode>) -> Option<std::sync::Arc<FrameRoots>> {
        let found = |frames: &[Frame]| {
            frames
                .iter()
                .find(|f| f.file == file && f.stamp == stamp && f.copies == copies)
                .map(|f| f.roots.clone())
        };
        if let Some(roots) = found(&FRAMES.lock().unwrap_or_else(|e| e.into_inner())) {
            return Some(roots);
        }
        // Read before the lock is taken, so the mounted files' lock is never taken inside it.
        let (reading, own) = crate::actions::ActionExecutor::mounted_reading(file)?;
        // Made from the reading the mount was made from, or not at all.
        if stamp.rsplit('|').next() != Some(reading.to_string().as_str()) {
            return None;
        }
        let own = {
            let mut frames = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
            // Another thread may have made the same one meanwhile.
            if let Some(roots) = found(&frames) {
                return Some(roots);
            }
            // Shared, unless a frame with other copies already shares it. Decided under the lock,
            // so two threads cannot both decide to share it.
            let mut sharing = SHARING.lock().unwrap_or_else(|e| e.into_inner());
            sharing.retain(|f| f.strong_count() > 0);
            let taken = sharing
                .iter()
                .filter_map(std::sync::Weak::upgrade)
                .any(|f| std::sync::Arc::ptr_eq(&f.top, &own));
            if !taken {
                let roots = std::sync::Arc::new(FrameRoots { top: own, copies: copies.clone(), shares: true });
                sharing.push(std::sync::Arc::downgrade(&roots));
                drop(sharing);
                frames.push(Frame { file: file.to_string(), stamp: stamp.to_string(), copies, roots: roots.clone(), bytes: Default::default() });
                return Some(roots);
            }
            own
        };
        // Made outside the lock: copying a large mounted document takes a while, and other
        // threads' passes look for their frames meanwhile.
        let mut top = own.as_ref().clone();
        // After the file's own top, so a context it declares there is found first.
        top.extend(copies.iter().cloned());
        let roots = std::sync::Arc::new(FrameRoots { top: std::sync::Arc::new(top), copies: Vec::new(), shares: false });
        let mut frames = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
        // Another thread may have made the same one meanwhile, and one copy is enough.
        if let Some(theirs) = found(&frames) {
            return Some(theirs);
        }
        frames.push(Frame { file: file.to_string(), stamp: stamp.to_string(), copies, roots: roots.clone(), bytes: Default::default() });
        Some(roots)
    }

    /// The host's copies of the contexts beside the top of a frame this thread's pass has handed
    /// out - see `FrameRoots` - and none for any other document, whose copies are in it.
    fn copies_beside(root: &[OverseerNode]) -> &[OverseerNode] {
        if !ANY_SHARED_IN_PASS.get() {
            return &[];
        }
        SHARED_IN_PASS
            .with(|held| {
                let held = held.try_borrow().ok()?;
                let frame = held.iter().find(|f| f.top.as_ptr() == root.as_ptr() && f.top.len() == root.len())?;
                // SAFETY: the frame is held here until the pass root is let go of, when no context
                // made from it is left - see `in_its_own_document` - and its copies are never
                // changed. A top no frame here shares is a copy, or not a frame at all.
                Some(unsafe { std::slice::from_raw_parts(frame.copies.as_ptr(), frame.copies.len()) })
            })
            .unwrap_or(&[])
    }

    /// A document's top-level nodes, and for a frame the copies beside them - what was one slice
    /// while a frame was a copy of its mounted document with the copies after its top.
    ///
    /// The copies are only looked for once the top is passed: a bare name is looked for at the
    /// top many times over in every formula of a large frame.
    fn top_level(root: &[OverseerNode]) -> impl Iterator<Item = &OverseerNode> {
        root.iter().chain(std::iter::once(root).flat_map(|root| Self::copies_beside(root).iter()))
    }

    /// Let go of the pass root, and of the frames it handed out.
    fn forget_pass_root() {
        Self::with_pass_root(|slot| *slot = None);
        SHARED_IN_PASS.with(|held| held.borrow_mut().clear());
        ANY_SHARED_IN_PASS.set(false);
    }

    /// Lets go of the frames nothing will ask for again: those of files that have changed since
    /// they were read, and those of an older reading of a mounted file than the one held now, from
    /// which the next frame of it would be made. A pass that is reading one keeps it - see
    /// `Boundary::frame`.
    ///
    /// With `unheld`, also those of a file the mounted files' cache no longer holds at all. Not as
    /// a pass begins: such a frame still serves the passes of the host being worked out, which
    /// read the file before the cache let it go. When the cache lets go of what nobody has used for
    /// a while, its frames go with it - see `document_cache::let_go_idle_everywhere`.
    pub fn let_go_of_stale_frames(unheld: bool) {
        let files: Vec<String> = {
            let frames = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
            let mut files: Vec<String> = frames.iter().map(|f| f.file.clone()).collect();
            files.sort();
            files.dedup();
            files
        };
        // Read before the lock is taken again, so the mounted files' lock is never taken inside it.
        let standing: Vec<(String, String, Option<String>)> = files
            .into_iter()
            .map(|file| {
                let stamp = crate::actions::mount_stamp(&file);
                let reading = crate::actions::ActionExecutor::mounted_reading(&file).map(|(r, _)| r.to_string());
                (file, stamp, reading)
            })
            .collect();
        FRAMES.lock().unwrap_or_else(|e| e.into_inner()).retain(|f| {
            let Some((_, stamp, reading)) = standing.iter().find(|(file, _, _)| *file == f.file) else {
                return true;
            };
            let own = f.stamp.split('|').next().unwrap_or_default();
            let current = match reading {
                Some(r) => f.stamp.rsplit('|').next() == Some(r.as_str()),
                None => !unheld,
            };
            own == stamp && current
        });
    }

    /// How many frames are held, and about how many bytes - for the server's memory report.
    pub fn frames_held() -> (usize, usize) {
        let frames = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
        // A frame that shares its top holds only the copies beside it: the top is counted with the
        // mounted files.
        (
            frames.len(),
            frames
                .iter()
                .map(|f| {
                    *f.bytes.get_or_init(|| {
                        crate::document_cache::footprint(if f.roots.shares { &f.roots.copies } else { &f.roots.top })
                    })
                })
                .sum(),
        )
    }

    /// Where a node of the pass's document is, named as the resolver names it.
    ///
    /// Every node's path, gathered the first time one is asked for and kept for the pass - the
    /// same walk the resolver makes, wrappers looked through and repeated names numbered, so a
    /// formula worked out here is keyed in the memo exactly as the resolver will key it.
    fn path_in_pass(node: &OverseerNode) -> Option<(&'static [OverseerNode], Vec<String>)> {
        Self::with_pass_root(|slot| {
            let held = slot.as_mut()?;
            // SAFETY: set by `begin_pass_over` from the document the pass reads, and cleared by
            // `end_pass_memo` before the pass lets go of it. Asked only while a node's formulas are
            // worked out, when nothing is written; the pass writes between, when nothing asks.
            let root: &'static [OverseerNode] =
                unsafe { std::slice::from_raw_parts(held.root, held.len) };
            let paths = held.paths.get_or_insert_with(|| {
                fn gather(
                    nodes: &[OverseerNode],
                    trail: &mut Vec<String>,
                    level: &mut crate::addressing::Level,
                    out: &mut std::collections::HashMap<usize, Vec<String>>,
                ) {
                    for n in nodes {
                        // Left out of view, nor anything under it: the resolver works out none of
                        // it, and a read works out none of it either - it reads such an entry as
                        // it always has. Nor is that in doubt, since no pass will store more.
                        if crate::resolver::not_worked_out(n) {
                            continue;
                        }
                        if crate::addressing::is_wrapper(n) {
                            out.insert(n as *const OverseerNode as usize, trail.clone());
                            gather(&n.children, trail, level, out);
                        } else {
                            trail.push(level.segment(&n.name));
                            out.insert(n as *const OverseerNode as usize, trail.clone());
                            gather(&n.children, trail, &mut crate::addressing::Level::default(), out);
                            trail.pop();
                        }
                    }
                }
                let mut out = std::collections::HashMap::new();
                // The top level is named without numbering, as the resolver's walk names it.
                for top in root {
                    let mut trail = vec![top.name.clone()];
                    out.insert(top as *const OverseerNode as usize, trail.clone());
                    gather(&top.children, &mut trail, &mut crate::addressing::Level::default(), &mut out);
                }
                out
            });
            let path = paths.get(&(node as *const OverseerNode as usize))?.clone();
            Some((root, path))
        })
    }

    /// Whether a search going down from somewhere in the pass's document could find a node of this
    /// name: whether any node outside the contexts bears it, which is where such a search looks.
    /// True outside a pass, or for another document, where nothing is known.
    ///
    /// A bare name is looked for under each ancestor in turn before the top is reached, and a name
    /// only the top's contexts answer to - `mode`, read by every theme a container's own context
    /// merges onto - was looked for through the whole document from each of them: two
    /// milliseconds a read on the project tracker, and every row's theme reads it nine times.
    /// A pass adds no node and renames none, so what it holds is known once for the pass.
    fn may_be_found_below(root: &[OverseerNode], name: &str) -> bool {
        Self::with_name_sets(root, |sets| {
            sets.all
                .get_or_insert_with(|| {
                    fn gather(nodes: &[OverseerNode], out: &mut std::collections::HashSet<String>) {
                        for n in nodes {
                            if crate::contexts::is_context(n) {
                                continue;
                            }
                            if !out.contains(&n.name) {
                                out.insert(n.name.clone());
                            }
                            gather(&n.children, out);
                        }
                    }
                    let mut out = std::collections::HashSet::new();
                    gather(root, &mut out);
                    out
                })
                .contains(name)
        })
        .unwrap_or(true)
    }

    /// Whether a search going down from this node could find a node of this name - the same
    /// question as `may_be_found_below`, asked of the node the search starts from.
    ///
    /// A bare name climbing out of a cell of a grid searches under the grid on its way up, and
    /// that is every node of every cell: `W`, read from each of a game of life's 400 cells and
    /// found two steps further up, cost 0.87 ms a read where `/life/W` cost 0.025. What is under
    /// a node is gathered once a pass, the first time a search starts there.
    fn may_be_found_under(root: &[OverseerNode], node: &OverseerNode, name: &str) -> bool {
        if !Self::may_be_found_below(root, name) {
            return false;
        }
        Self::with_name_sets(root, |sets| {
            sets.below
                .entry(node as *const OverseerNode as usize)
                .or_insert_with(|| {
                    // What `find_value_by_name_deep_from` can land on: no context, and no wrapper,
                    // which it looks through without matching.
                    fn gather(nodes: &[OverseerNode], out: &mut std::collections::HashSet<String>) {
                        for n in nodes {
                            if crate::contexts::is_context(n) {
                                continue;
                            }
                            if !crate::addressing::is_wrapper(n) && !out.contains(&n.name) {
                                out.insert(n.name.clone());
                            }
                            gather(&n.children, out);
                        }
                    }
                    let mut out = std::collections::HashSet::new();
                    gather(&node.children, &mut out);
                    out
                })
                .contains(name)
        })
        .unwrap_or(true)
    }

    /// The names gathered for `root` this pass: the pass's document's, or a frame's that one of
    /// its boundaries handed out. `None` for any other document, or outside a pass.
    ///
    /// A mounted node's formulas are worked out in its frame, and a bare name its host's context
    /// answers was looked for through the whole mounted list from every ancestor on the way up
    /// to the top: `accent`, read by each of 2000 mounted entries, cost ten times what it cost in
    /// the file's own pass. Only a frame the pass holds is keyed by its pointer - it neither moves
    /// nor changes until the pass root is let go of, and its sets with it.
    fn with_name_sets<R>(root: &[OverseerNode], f: impl FnOnce(&mut NameSets) -> R) -> Option<R> {
        Self::with_pass_root(|slot| {
            let held = slot.as_mut()?;
            if held.root == root.as_ptr() && held.len == root.len() {
                return Some(f(&mut held.names));
            }
            let is_frame = held.boundaries.as_ref()?.iter().any(|b| {
                matches!(&b.frame, Some(Some(frame)) if frame.top.as_ptr() == root.as_ptr() && frame.top.len() == root.len())
            });
            if !is_frame {
                return None;
            }
            Some(f(held.frame_names.entry((root.as_ptr() as usize, root.len())).or_default()))
        })
    }

    /// What a node reached without its path reads as - an entry of a list handed to a lambda, to
    /// `sum`, to `first` - worked out now if the pass has not got to it.
    ///
    /// The stored answer when there is one, exactly as before. When there is not, the entry used
    /// to read as nothing, or as its formula worked out against the path of whatever was asking,
    /// where `../food` names something else entirely: a day's total came out 0 on the first pass
    /// and right on the second, and everything read from the total a pass after that. Worked out
    /// where the entry really is, it is the answer the pass will store, and the chain is done in
    /// one pass.
    fn value_of_node(node: &OverseerNode) -> Option<OverseerValue> {
        if Self::unworked(&node.parameters) {
            if let Some((root, path)) = Self::path_in_pass(node) {
                // Not read on behalf of whatever asked: it read the list this sits in - see
                // `dependencies::apart`.
                return crate::dependencies::apart(|| {
                    Self::get_effective_value_for_node(node, &path, root).ok()
                });
            }
        }
        Self::get_effective_param(&node.parameters, "value").cloned()
    }

    /// Evaluate a formula expression string within the given context
    /// Results cached for the duration of one evaluation pass.
    ///
    /// Off by default. The resolver switches it on around a pass, during which every read
    /// goes through an immutable snapshot of the document; outside that window the document
    /// is being mutated and a cache would serve stale values. Thread-local because passes
    /// run on whichever thread the command arrived on.
    fn with_memo<R>(
        f: impl FnOnce(
            &mut Option<std::collections::HashMap<(String, String), (OverseerValue, Vec<String>)>>,
        ) -> R,
    ) -> R {
        thread_local! {
            static MEMO: std::cell::RefCell<
                Option<std::collections::HashMap<(String, String), (OverseerValue, Vec<String>)>>,
            > = const { std::cell::RefCell::new(None) };
        }
        MEMO.with(|cell| f(&mut cell.borrow_mut()))
    }

    /// Start caching. Call once per pass; the previous contents are discarded.
    pub fn begin_pass_memo() {
        Self::with_memo(|slot| *slot = Some(std::collections::HashMap::new()));
        Self::with_index_cache(|slot| *slot = Some(std::collections::HashMap::new()));
    }

    /// Stop caching. Anything evaluated after this is computed fresh.
    pub fn end_pass_memo() {
        Self::with_memo(|slot| *slot = None);
        Self::with_index_cache(|slot| *slot = None);
        Self::forget_pass_root();
    }

    /// The indexes built during this pass, by the list they describe and the field they key on.
    ///
    /// `None` outside a pass, for the same reason the formula memo is: an index is only sound
    /// while the document is read from an unchanging snapshot, and the addresses keying it belong
    /// to that snapshot. Discarded and rebuilt each pass, because each pass takes a fresh one.
    ///
    /// A stored `None` is a verdict rather than a gap - it records that this list cannot be
    /// indexed, so a list of numbers is examined once instead of on each of thousands of calls.
    fn with_index_cache<R>(
        f: impl FnOnce(
            &mut Option<std::collections::HashMap<(usize, String), Option<EqualityIndex>>>,
        ) -> R,
    ) -> R {
        thread_local! {
            static INDEXES: std::cell::RefCell<
                Option<std::collections::HashMap<(usize, String), Option<EqualityIndex>>>,
            > = const { std::cell::RefCell::new(None) };
        }
        INDEXES.with(|cell| f(&mut cell.borrow_mut()))
    }

    /// The answer, and what it was worked out from.
    fn memo_lookup(key: &(String, String)) -> Option<(OverseerValue, Vec<String>)> {
        Self::with_memo(|slot| slot.as_ref().and_then(|m| m.get(key).cloned()))
    }

    fn memo_store(key: &(String, String), value: OverseerValue, reads: Vec<String>) {
        Self::with_memo(|slot| {
            if let Some(m) = slot.as_mut() {
                m.insert(key.clone(), (value, reads));
            }
        });
    }

    pub fn evaluate_formula(
        formula: &str,
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        // Within an evaluation pass the document is read from an immutable snapshot, so the
        // same formula at the same path cannot produce two answers. It does get asked
        // repeatedly though - once for the node that owns it, and again every time another
        // formula reads through that node - which is how a single aggregate over the history
        // list came to be evaluated hundreds of times per pass and dominate the cost of an
        // interaction.
        //
        // Lambda bindings are deliberately excluded: inside `filter(|x| ...)` the same text
        // means something different for each item, and the key would have to capture that.
        // The expensive formulas are the top-level aggregates, which have no bindings.
        let memo_key = if context.var_bindings.is_empty() {
            let mut at = context.node_path.join("/");
            // A mounted node's formula is worked out at its path in its own document, which may
            // be the path of something else in the host.
            if !Self::is_the_pass_root(context.document_root) {
                at.insert_str(0, &format!("{:p}|", context.document_root.as_ptr()));
            }
            Some((at, formula.to_string()))
        } else {
            None
        };
        if let Some(key) = memo_key.as_ref() {
            if let Some((hit, reads)) = Self::memo_lookup(key) {
                // The answer came from the cache, so none of the reads that produced it happen
                // again - and whatever asked for it would look as though it depends on nothing.
                // Saying them again is what the second evaluation would have done.
                crate::dependencies::replay_reads(&reads);
                return Ok(hit);
            }
        }
        // Worked out under its own name, so its reads can be kept with it as well as attributed
        // to whatever asked. Costs nothing when no graph is being recorded.
        let cuts_before = Self::circles_cut();
        let (outcome, reads) = crate::dependencies::reads_while(
            // Built only when it will be used: this runs for every formula in the document on
            // every pass, and joining a path and a formula into a string each time made opening
            // the food tracker six times slower than resolving it.
            || format!("{}${}", context.node_path.join("/"), formula),
            || Self::evaluate_formula_uncached(formula, context),
        );
        // Not kept when a circle was cut on the way: that answer is what the formula says with
        // one of the fields it depends on standing in for itself, which is not what it says. Kept,
        // it was handed to the next evaluation of the same formula as though it were - `grams /
        // portion_weight` came out one way on a node's first round and another on its second,
        // and the value moved a pass later for no reason in the document.
        if let (Some(key), Ok(value)) = (memo_key, outcome.as_ref()) {
            if Self::circles_cut() == cuts_before {
                Self::memo_store(&key, value.clone(), reads);
            }
        }
        outcome
    }

    fn evaluate_formula_uncached(
        formula: &str,
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        debug_evaluator!(
            "[EVAL] Start evaluate_formula at path {:?}: {}",
            context.node_path,
            formula
        );
        // Parse the formula expression
        let expression = match Self::parse_expression(formula) {
            Ok(expr) => expr,
            Err(_err) => {
                debug_evaluator!(
                    "[EVAL] Parse error at {:?}: <hidden> => '{}'",
                    context.node_path,
                    formula
                );
                return Err(OverseerError::FormulaError(
                    "invalid formula error".to_string(),
                ));
            }
        };
        debug_evaluator!("[EVAL] Parsed AST: {:?}", expression);

        // Cycle guard: if this (path,formula) is already in progress, short-circuit to Null
        let key = Self::guard_key(&context.node_path, formula);
        let in_progress = Self::EVAL_GUARD.with(|set| {
            let mut set = set.borrow_mut();
            if set.contains(&key) {
                true
            } else {
                set.insert(key.clone());
                false
            }
        });
        if in_progress {
            debug_evaluator!("[EVAL] Cycle detected for key {}, returning Null", key);
            // A circle cut, like any other - see `circles_cut`. Uncounted, the Null it stands in
            // with was kept in the memo by whatever was working it out.
            CIRCLES_CUT.with(|c| c.set(c.get() + 1));
            Self::doubt_about(|| format!("circle in formula {}", key));
            return Ok(OverseerValue::Null);
        }

        // Evaluate the parsed expression
        let result = Self::evaluate_expression(&expression, context);
        // Clear guard for this key
        Self::EVAL_GUARD.with(|set| {
            set.borrow_mut().remove(&key);
        });
        debug_evaluator!(
            "[EVAL] End evaluate_formula at path {:?}: result = {:?}",
            context.node_path,
            result
        );
        result
    }

    /// Parse a formula string into a FormulaExpression
    fn parse_expression(input: &str) -> Result<FormulaExpression, String> {
        let trimmed = input.trim();
        match expression(trimmed) {
            Ok((remaining, expr)) => {
                if remaining.trim().is_empty() {
                    Ok(expr)
                } else {
                    Err(format!("Unexpected characters: {}", remaining))
                }
            }
            Err(_) => Err("Failed to parse expression".to_string()),
        }
    }

    /// Evaluate a parsed FormulaExpression within the given context
    fn evaluate_expression(
        expr: &FormulaExpression,
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        debug_evaluator!("[EVAL] Eval expr at {:?}: {:?}", context.node_path, expr);
        match expr {
            FormulaExpression::Number(n) => {
                // Return as Integer (i64) if whole number, otherwise Float
                if n.fract() == 0.0 && *n >= i64::MIN as f64 && *n <= i64::MAX as f64 {
                    Ok(OverseerValue::Integer(*n as i64))
                } else {
                    Ok(OverseerValue::Float(*n))
                }
            }
            FormulaExpression::StringLiteral(s) => Ok(OverseerValue::String(s.clone())),
            FormulaExpression::BooleanLiteral(b) => Ok(OverseerValue::Boolean(*b)),
            FormulaExpression::FieldReference(field_name) => {
                debug_evaluator!(
                    "[EVAL] Resolve field '{}' at {:?}",
                    field_name,
                    context.node_path
                );
                let out = Self::resolve_field_reference(field_name, context);
                debug_evaluator!("[EVAL] Resolved field '{}' => {:?}", field_name, out);
                out
            }
            FormulaExpression::PathReference(path) => {
                debug_evaluator!("[EVAL] Resolve path {:?} at {:?}", path, context.node_path);
                let out = Self::resolve_path_reference(path, context);
                debug_evaluator!("[EVAL] Resolved path {:?} => {:?}", path, out);
                out
            }
            FormulaExpression::PathParam { path, param } => {
                debug_evaluator!(
                    "[EVAL] Resolve path param {:?}.{} at {:?}",
                    path,
                    param,
                    context.node_path
                );
                let out = Self::resolve_path_param(path, param, context);
                debug_evaluator!(
                    "[EVAL] Resolved path param {:?}.{} => {:?}",
                    path,
                    param,
                    out
                );
                out
            }
            FormulaExpression::Lambda { .. } => Err(OverseerError::FormulaError(
                "Unexpected top-level lambda; use inside map/filter/reduce".to_string(),
            )),
            FormulaExpression::MethodChain { base, calls } => {
                debug_evaluator!(
                    "[EVAL] Method chain on base {:?} with calls {:?}",
                    base,
                    calls
                );
                let out = Self::evaluate_method_chain(base, calls, context, None);
                debug_evaluator!("[EVAL] Method chain result => {:?}", out);
                out
            }
            FormulaExpression::UnaryOp { operator, expr } => match operator {
                UnaryOperator::Not => {
                    let val = Self::evaluate_expression(expr, context)?;
                    let b = Self::value_to_bool(&val)?;
                    Ok(OverseerValue::Boolean(!b))
                }
                UnaryOperator::Negate => match Self::evaluate_expression(expr, context)? {
                    OverseerValue::Null => Ok(OverseerValue::Null),
                    OverseerValue::Integer(i) => Ok(i
                        .checked_neg()
                        .map(OverseerValue::Integer)
                        .unwrap_or(OverseerValue::Float(-(i as f64)))),
                    OverseerValue::Float(f) => Ok(OverseerValue::Float(-f)),
                    other => Self::value_to_number(&other)
                        .map(|n| OverseerValue::Float(-n))
                        .map_err(|_| OverseerError::FormulaError("Cannot negate a value that is not a number".to_string())),
                },
            },
            FormulaExpression::BinaryOp {
                left,
                operator,
                right,
            } => {
                // Short-circuit for boolean ops
                match operator {
                    BinaryOperator::And => {
                        let left_val = Self::evaluate_expression(left, context)?;
                        let lb = Self::value_to_bool(&left_val)?;
                        if !lb {
                            return Ok(OverseerValue::Boolean(false));
                        }
                        let right_val = Self::evaluate_expression(right, context)?;
                        let rb = Self::value_to_bool(&right_val)?;
                        Ok(OverseerValue::Boolean(rb))
                    }
                    BinaryOperator::Or => {
                        let left_val = Self::evaluate_expression(left, context)?;
                        let lb = Self::value_to_bool(&left_val)?;
                        if lb {
                            return Ok(OverseerValue::Boolean(true));
                        }
                        let right_val = Self::evaluate_expression(right, context)?;
                        let rb = Self::value_to_bool(&right_val)?;
                        Ok(OverseerValue::Boolean(rb))
                    }
                    _ => {
                        let left_val = Self::evaluate_expression(left, context)?;
                        let right_val = Self::evaluate_expression(right, context)?;
                        let res = Self::apply_binary_operator(&left_val, operator, &right_val);
                        debug_evaluator!(
                            "[EVAL] Binary {:?} {:?} {:?} => {:?}",
                            left_val,
                            operator,
                            right_val,
                            res
                        );
                        res
                    }
                }
            }
            FormulaExpression::FunctionCall { name, args } => {
                debug_evaluator!("[EVAL] Function call {} with {} args", name, args.len());
                let out = Self::evaluate_function_call(name, args, context);
                debug_evaluator!("[EVAL] Function {} => {:?}", name, out);
                out
            }
            FormulaExpression::Conditional {
                condition,
                then_branch,
                else_branch,
            } => {
                let cond_val = Self::evaluate_expression(condition, context)?;
                let cond_bool = Self::value_to_bool(&cond_val)?;
                debug_evaluator!("[EVAL] Ternary condition {:?} => {}", cond_val, cond_bool);
                if cond_bool {
                    Self::evaluate_expression(then_branch, context)
                } else {
                    Self::evaluate_expression(else_branch, context)
                }
            }
            FormulaExpression::PathFollow { base, segments } => {
                // Resolve base to a node, then follow child segments and return final node's effective value
                //
                // Nothing to follow from is not a broken formula. A lookup that matched no entry
                // has answered the question - there is no such shop, no such food - and a field
                // read from that answer is nothing, not an error. Records written before a list
                // existed read "invalid formula error" in that column otherwise, for ever.
                //
                // Still an error when the base names several: which one `/name` meant is a
                // question the document has not answered, and guessing at it would be worse than
                // saying so. Still an error when a segment names something that is not there,
                // which is a mistake in the document rather than a fact about the data - that is
                // handled below and deliberately left alone.
                let found = Self::eval_expr_to_nodes(base, context, true);
                if let Some(matched) = &found {
                    if matched.is_empty() {
                        // `first(default)` gives its default when there is nothing, whatever
                        // path follows it: `.first("")/title` on an empty list is "".
                        if let FormulaExpression::MethodChain { calls, .. } = base.as_ref() {
                            if let Some(MethodCall { name, args }) = calls.last() {
                                if name == "first" {
                                    if let Some(default) = args.first() {
                                        return Self::evaluate_expression(default, context);
                                    }
                                }
                            }
                        }
                        return Ok(OverseerValue::Null);
                    }
                    if matched.len() > 1 {
                        return Err(OverseerError::FormulaError(format!(
                            "{} things match, so which one is meant by /{} is not said",
                            matched.len(),
                            segments.join("/")
                        )));
                    }
                }
                if let Some(mut cur) = found.and_then(|m| m.into_iter().next()) {
                    let mut p = context.node_path.clone();
                    for seg in segments {
                        if let Some(next) = cur
                            .get_accessible_children()
                            .into_iter()
                            .find_step(seg)
                        {
                            p.push(step_name(seg));
                            cur = next;
                        } else {
                            return Err(OverseerError::FormulaError(format!(
                                "Path segment not found: {}",
                                seg
                            )));
                        }
                    }
                    // Read where the node really is. The path built above is the reader's with the
                    // segments added - `A1/next_v/v` for `Row.at(1, 0)/v` - and a formula nobody
                    // had worked out yet was worked out there, so a bare name in it climbed to
                    // the reader's cell instead of its own, and the read was recorded against a
                    // path that does not exist. Outside a pass there is no map of real paths,
                    // and the path stays as it was.
                    if let Some((_, real)) = Self::path_in_pass(cur) {
                        p = real;
                    }
                    return FormulaEvaluator::get_effective_value_for_node(
                        cur,
                        &p,
                        context.document_root,
                    );
                }
                Err(OverseerError::FormulaError(
                    "Base of path does not resolve to a node".to_string(),
                ))
            }
        }
    }

    /// Resolve a simple field reference within the current node
    fn resolve_field_reference(
        field_name: &str,
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        debug_evaluator!(
            "[EVAL] resolve_field_reference '{}' at {:?}",
            field_name,
            context.node_path
        );
        // Strategy:
        // 0) Lambda-bound variable lookup
        if let Some(bound) = context.var_bindings.get(field_name) {
            debug_evaluator!("[EVAL] '{}' bound in lambda: {:?}", field_name, bound);
            return match bound {
                BoundValue::Value(v) => Ok(v.clone()),
                BoundValue::Node(n, list) => {
                    Self::note_read_through(list, &[]);
                    if let Some(v) = Self::value_of_node(n) {
                        Ok(v)
                    } else {
                        Err(OverseerError::FormulaError(format!(
                            "Bound node '{}' has no value",
                            field_name
                        )))
                    }
                }
            };
        }
        // 1) Try current node's parameters by exact field name
        // Safety-first: use effective/computed value to avoid self-recursive evaluation.
        if let Some(val) = Self::param_before_child(context.current_node, field_name) {
            return Ok(val.clone());
        }

        // 2) Try to find a child node with this name and return its effective value (value or fallback)
        if let Some(child) = context
            .current_node
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == field_name)
        {
            debug_evaluator!("[EVAL] Found child '{}' under current node", field_name);
            let mut path = context.node_path.clone();
            let mut below = Vec::new();
            if Self::trail_to_child(context.current_node, field_name, &mut below) {
                path.extend(below);
            } else {
                path.push(child.name.clone());
            }
            return FormulaEvaluator::get_effective_value_for_node(
                child,
                &path,
                context.document_root,
            );
        }

        // 3) Look up in parent scope: siblings or parent parameters
        if !context.node_path.is_empty() {
            // Walk up the ancestor chain from nearest parent to root. A wrapper is no step of its
            // path, which is its parent's already, so its parent is the whole path: dropping a
            // step there skipped the entry a wrapper sits in, and a card's unnamed div found the
            // first entry's `open` rather than its own.
            let nearest = if crate::addressing::is_wrapper(context.current_node) {
                context.node_path.len()
            } else {
                context.node_path.len() - 1
            };
            for end in (1..=nearest).rev() {
                let ancestor_path = &context.node_path[..end];
                if let Some(ancestor) =
                    FormulaEvaluator::resolve_path_to_node(ancestor_path, context.document_root)
                {
                    debug_evaluator!(
                        "[EVAL] Searching ancestor {:?} for '{}'",
                        ancestor_path,
                        field_name
                    );
                    // a) Ancestor parameters by key: use effective/computed only (avoid evaluating raw formulas here)
                    if let Some(val) = Self::param_before_child(ancestor, field_name) {
                        return Ok(val.clone());
                    }
                    // b) Child of ancestor by name
                    if let Some(child) = ancestor
                        .get_accessible_children()
                        .into_iter()
                        .find(|c| c.name == field_name)
                    {
                        debug_evaluator!(
                            "[EVAL] Found ancestor child '{}' under {:?}",
                            field_name,
                            ancestor_path
                        );
                        let mut path = ancestor_path.to_vec();
                        let mut below = Vec::new();
                        if Self::trail_to_child(ancestor, field_name, &mut below) {
                            path.extend(below);
                        } else {
                            path.push(child.name.clone());
                        }
                        return FormulaEvaluator::get_effective_value_for_node(
                            child,
                            &path,
                            context.document_root,
                        );
                    }
                    // c) Deep search under ancestor (first match)
                    let mut below: Vec<String> = Vec::new();
                    let found_below = if Self::may_be_found_under(context.document_root, ancestor, field_name) {
                        FormulaEvaluator::find_value_by_name_deep_from(ancestor, field_name, &mut below)
                    } else {
                        None
                    };
                    let found_below = found_below.filter(|_| {
                        crate::lookup::may(crate::lookup::Fallback::BelowAncestors, || format!("{} under {}", field_name, ancestor_path.join("/")))
                    });
                    if let Some(val) = found_below {
                        let mut walked = ancestor_path.to_vec();
                        walked.extend(below);
                        crate::dependencies::note_read(&walked);
                        return Ok(val);
                    }
                }
            }
        }

        // 3) If current node is a simple field node (int/string/etc.), allow shorthand resolving its own value
        if field_name == "value" {
            if let Some(v) = Self::get_effective_param(&context.current_node.parameters, "value") {
                return Ok(v.clone());
            }
        }

        // 4) Fallback: search the entire document for a node with this name and return its value
        // The top of the document is the last of the ancestors: what stands there, a top-level
        // wrapper looked through, is in scope of everything below it.
        let at_the_top = FormulaEvaluator::top_level(context.document_root).find_map(|n| {
            if crate::addressing::is_wrapper(n) {
                Self::accessible_child(n, field_name)
            } else {
                (n.name == field_name).then_some(n)
            }
        });
        if let Some(node) = at_the_top {
            return FormulaEvaluator::get_effective_value_for_node(
                node,
                &[node.name.clone()],
                context.document_root,
            );
        }
        let anywhere = FormulaEvaluator::find_node_by_name(context.document_root, field_name).filter(|_| {
            crate::lookup::may(crate::lookup::Fallback::AnywhereByName, || format!("{} from {}", field_name, context.node_path.join("/")))
        });
        if let Some(node) = anywhere {
            debug_evaluator!(
                "[EVAL] Global fallback found node '{}' at root search",
                field_name
            );
            let guess_path = vec![node.name.clone()];
            return FormulaEvaluator::get_effective_value_for_node(
                node,
                &guess_path,
                context.document_root,
            );
        }

        Err(OverseerError::FormulaError(format!(
            "Unknown field '{}' in current scope",
            field_name
        )))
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

    /// Resolve a path reference like ../field, ../../other or ./own
    fn resolve_path_reference(
        path: &[String],
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        Self::follow_path_reference(path, context).or_else(|why| {
            let Some((at, rest)) = Self::past_a_copy(path, context) else {
                return Err(why);
            };
            let Some(node) = Self::resolve_path_to_node(&at, context.document_root) else {
                return Err(why);
            };
            let from = EvaluationContext::new_with_current(node, at, context.document_root);
            Self::follow_path_reference(&rest, &from).map_err(|_| why)
        })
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
            at.push(next.name.clone());
            node = next;
        }
        None
    }

    fn follow_path_reference(
        path: &[String],
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        debug_evaluator!(
            "[EVAL] resolve_path_reference {:?} at {:?}",
            path,
            context.node_path
        );
        if path.is_empty() {
            return Err(OverseerError::FormulaError(
                "Empty path reference".to_string(),
            ));
        }

        // Case 0: "/"-anchored paths (within current container/nearest ancestor containing first segment)
        if path[0] == "/" {
            let segments = &path[1..];
            if segments.is_empty() {
                return Err(OverseerError::FormulaError(
                    "Path missing target after /".to_string(),
                ));
            }
            // Find nearest ancestor that contains the first segment as a child; fallback to current
            let mut base_path = context.node_path.clone();
            let mut found_start = context.current_node;
            let first_seg = &segments[0];
            let mut end = context.node_path.len();
            let mut found = false;
            while end > 0 {
                if let Some(candidate) = Self::resolve_path_to_node(
                    &context.node_path[..end].to_vec(),
                    context.document_root,
                ) {
                    if candidate
                        .get_accessible_children()
                        .into_iter()
                        .find_step(first_seg).is_some()
                    {
                        found_start = candidate;
                        base_path = context.node_path[..end].to_vec();
                        debug_evaluator!(
                            "[EVAL] '/' anchored base {:?} chosen for first seg '{}'",
                            base_path,
                            first_seg
                        );
                        found = true;
                        break;
                    }
                }
                end -= 1;
            }
            let mut skip_first = false;
            if !found {
                // Fallback: treat as absolute root path if a top-level node matches first segment
                if let Some(root_match) =
                    FormulaEvaluator::top_level(context.document_root).find_step(first_seg)
                {
                    found_start = root_match;
                    base_path = vec![first_seg.clone()];
                    debug_evaluator!(
                        "[EVAL] '/' absolute base {:?} chosen at root for first seg '{}'",
                        base_path,
                        first_seg
                    );
                    skip_first = true;
                }
            }
            // Traverse all but last via children names from found_start
            let mut current = found_start;
            let mut p = base_path.clone();
            let start_idx = if skip_first { 1 } else { 0 };
            for seg in &segments[start_idx..segments.len().saturating_sub(1)] {
                if let Some(next) = current
                    .get_accessible_children()
                    .into_iter()
                    .find_step(seg)
                {
                    p.push(step_name(seg));
                    current = next;
                } else {
                    return Err(OverseerError::FormulaError(format!(
                        "Path segment not found: {}",
                        seg
                    )));
                }
            }
            let last = segments.last().unwrap();
            // Where this read landed - see `dependencies`. Recorded here rather than at the path
            // helper, which is also used to probe ancestors while looking for a base: recording
            // those made every value look as though it read its own container.
            //
            // The node the last step was taken from only when the read is of one of its
            // parameters, or is looked for anywhere below it. A field read of it is recorded as
            // the field: `/game/seed` recorded `game` as well, and every cell of the board under
            // it then reached each cell's `roll`.
            // Final segment can be either a parameter on current or a child node's value
            if let Some(val) = Self::param_before_child(current, last) {
                crate::dependencies::note_read(&p);
                if let OverseerValue::Formula(formula_expr) = val {
                    let child_ctx =
                        EvaluationContext::new_with_current(current, p, context.document_root);
                    return FormulaEvaluator::evaluate_formula(formula_expr, &child_ctx);
                }
                return Ok(val.clone());
            }
            if let Some(child) = current
                .get_accessible_children()
                .into_iter()
                .find_step(last)
            {
                // Return the child's effective value (handles computed, raw, and fallback-on-demand)
                p.push(step_name(last));
                crate::dependencies::note_read(&p);
                return FormulaEvaluator::get_effective_value_for_node(
                    child,
                    &p,
                    context.document_root,
                );
            }
            crate::dependencies::note_read(&p);
            let below = || {
                crate::lookup::may(crate::lookup::Fallback::BelowAncestors, || format!("/{} from {}", segments.join("/"), context.node_path.join("/")))
            };
            // Fallback: deep search within found_start subtree
            if let Some(v) = FormulaEvaluator::find_value_by_name_deep(found_start, last).filter(|_| below()) {
                return Ok(v);
            }
            // NEW Fallback: search upwards across ancestors for a descendant with this name
            let mut up_end = context.node_path.len();
            while up_end > 0 {
                let anc = &context.node_path[..up_end];
                if let Some(node) = Self::resolve_path_to_node(anc, context.document_root) {
                    if let Some(v) = FormulaEvaluator::find_value_by_name_deep(node, last).filter(|_| below()) {
                        return Ok(v);
                    }
                }
                up_end -= 1;
            }
            return Err(OverseerError::FormulaError(format!(
                "Unknown field '{}' at target path",
                last
            )));
        }

        // Case A: identifier-based relative path (e.g., GrandChild/Inner/x)
        if Self::steps_up(path).is_none() {
            // If first segment is a bound variable naming a node, resolve relative to it
            if let Some(BoundValue::Node(start, list)) = context.var_bindings.get(&path[0]) {
                // Traverse remaining segments from the bound node
                if path.len() == 1 {
                    Self::note_read_through(list, &[]);
                    // Just the variable name; return its value param if present
                    if let Some(v) = Self::value_of_node(start) {
                        return Ok(v);
                    }
                    return Err(OverseerError::FormulaError(format!(
                        "Bound node '{}' has no value",
                        path[0]
                    )));
                }
                let mut node = *start;
                let mut traversed_all = true;
                for (i, seg) in path[1..].iter().enumerate() {
                    if let Some(next) = node
                        .get_accessible_children()
                        .into_iter()
                        .find_step(seg)
                    {
                        node = next;
                    } else {
                        // Whatever is found from here is found on or under the node reached.
                        Self::note_read_through(list, &path[1..1 + i]);
                        // Allow final segment to be a parameter on current node
                        if i == path.len() - 2 {
                            // since we skipped first, len-2 is last index here
                            if let Some(v) = Self::get_effective_param(&node.parameters, seg) {
                                return Ok(v.clone());
                            }
                            // If raw parameter exists as a Formula, evaluate it on-demand at this node
                            if let Some(OverseerValue::Formula(formula_expr)) =
                                node.parameters.get(seg)
                            {
                                let child_ctx = EvaluationContext::new_with_current(
                                    node,
                                    context.node_path.clone(),
                                    context.document_root,
                                );
                                return FormulaEvaluator::evaluate_formula(
                                    formula_expr,
                                    &child_ctx,
                                );
                            }
                            // Deep-search fallback for single-segment access like x/field
                            if path.len() == 2 {
                                if let Some(v) = FormulaEvaluator::find_value_by_name_deep(*start, seg)
                                    .filter(|_| crate::lookup::may(crate::lookup::Fallback::BelowBoundNode, || format!("{} from {}", path.join("/"), context.node_path.join("/"))))
                                {
                                    return Ok(v);
                                }
                            }
                        }
                        traversed_all = false;
                        break;
                    }
                }
                if traversed_all {
                    Self::note_read_through(list, &path[1..]);
                    // Prefer node's value
                    if let Some(v) = Self::value_of_node(node) {
                        return Ok(v);
                    }
                    // If no computed value yet and raw value is a Formula, evaluate it now in the child's context
                    if let Some(OverseerValue::Formula(formula_expr)) = node.parameters.get("value")
                    {
                        // Build a best-effort path by appending this node's name to the current path
                        let mut p = context.node_path.clone();
                        p.push(node.name.clone());
                        let child_ctx =
                            EvaluationContext::new_with_current(node, p, context.document_root);
                        return FormulaEvaluator::evaluate_formula(formula_expr, &child_ctx);
                    }
                    // Or treat last as parameter on that node
                    if let Some(last) = path.last() {
                        if let Some(v) = Self::get_effective_param(&node.parameters, last) {
                            return Ok(v.clone());
                        }
                        // If raw parameter exists as a Formula, evaluate it on-demand at this node
                        if let Some(OverseerValue::Formula(formula_expr)) =
                            node.parameters.get(last)
                        {
                            let child_ctx = EvaluationContext::new_with_current(
                                node,
                                context.node_path.clone(),
                                context.document_root,
                            );
                            return FormulaEvaluator::evaluate_formula(formula_expr, &child_ctx);
                        }
                    }
                } else if path.len() == 2 {
                    // If we couldn't traverse and it's a simple x/field shape, deep-search under the bound node
                    let target = &path[1];
                    if let Some(v) = FormulaEvaluator::find_value_by_name_deep(*start, target)
                        .filter(|_| crate::lookup::may(crate::lookup::Fallback::BelowBoundNode, || format!("{} from {}", path.join("/"), context.node_path.join("/"))))
                    {
                        return Ok(v);
                    }
                }
                return Err(OverseerError::FormulaError(format!(
                    "Path not found from bound var: {}",
                    path.join("/")
                )));
            }
            // Try from current node upward until a matching child chain is found
            let mut end = context.node_path.len();
            while end > 0 {
                let anc_path = &context.node_path[..end];
                if let Some(mut node) =
                    FormulaEvaluator::resolve_path_to_node(anc_path, context.document_root)
                {
                    let mut traversed_all = true;
                    for (i, seg) in path.iter().enumerate() {
                        if let Some(next) = node
                            .get_accessible_children()
                            .into_iter()
                            .find_step(seg)
                        {
                            node = next;
                        } else {
                            // Allow final segment to be a parameter on current node
                            if i == path.len() - 1 {
                                if let Some(v) = Self::get_effective_param(&node.parameters, seg) {
                                    return Ok(v.clone());
                                }
                                // If raw parameter exists as a Formula, evaluate it on-demand at this node
                                if let Some(OverseerValue::Formula(formula_expr)) =
                                    node.parameters.get(seg)
                                {
                                    let p = anc_path.to_vec();
                                    let child_ctx = EvaluationContext::new_with_current(
                                        node,
                                        p,
                                        context.document_root,
                                    );
                                    return FormulaEvaluator::evaluate_formula(
                                        formula_expr,
                                        &child_ctx,
                                    );
                                }
                            }
                            traversed_all = false;
                            break;
                        }
                    }
                    if traversed_all {
                        // If we ended on a node (e.g., x), return its effective value (supports fallback)
                        let mut p = anc_path.to_vec();
                        p.extend(path.iter().cloned());
                        return FormulaEvaluator::get_effective_value_for_node(
                            node,
                            &p,
                            context.document_root,
                        );
                    }
                }
                end -= 1;
            }
            // Extra root-level fallback: if first segment matches a top-level node, start from there
            if let Some(first) = path.first() {
                if let Some(mut node) = FormulaEvaluator::top_level(context.document_root).find_step(first) {
                    if path.len() == 1 {
                        return FormulaEvaluator::get_effective_value_for_node(
                            node,
                            &[step_name(first)],
                            context.document_root,
                        );
                    }
                    let mut p = vec![step_name(first)];
                    for (i, seg) in path.iter().enumerate().skip(1) {
                        if let Some(next) = node
                            .get_accessible_children()
                            .into_iter()
                            .find_step(seg)
                        {
                            p.push(step_name(seg));
                            node = next;
                        } else {
                            if i == path.len() - 1 {
                                if let Some(v) = Self::get_effective_param(&node.parameters, seg) {
                                    return Ok(v.clone());
                                }
                                if let Some(OverseerValue::Formula(formula_expr)) =
                                    node.parameters.get(seg)
                                {
                                    let child_ctx = EvaluationContext::new_with_current(
                                        node,
                                        p,
                                        context.document_root,
                                    );
                                    return FormulaEvaluator::evaluate_formula(
                                        formula_expr,
                                        &child_ctx,
                                    );
                                }
                            }
                            break;
                        }
                    }
                    // Ended on a node; return its effective value
                    return FormulaEvaluator::get_effective_value_for_node(
                        node,
                        &p,
                        context.document_root,
                    );
                }
            }
            return Err(OverseerError::FormulaError(format!(
                "Path not found: {}",
                path.join("/")
            )));
        }

        // Case B: ../-prefixed paths, and ./ ones, which are the same with no hops
        let (hops, idx) = Self::steps_up(path).ok_or_else(|| {
            OverseerError::FormulaError("Path must start with '..' or './'".to_string())
        })?;
        // Remaining path after hopping up
        let remaining = &path[idx..];
        if remaining.is_empty() {
            return Err(OverseerError::FormulaError(
                "Path missing target after ..".to_string(),
            ));
        }

        // Compute ancestor path by removing `hops` segments from the end of node_path
        if context.node_path.len() < hops {
            return Err(OverseerError::FormulaError(
                "Path climbs above root".to_string(),
            ));
        }
        let ancestor_segments = &context.node_path[..context.node_path.len() - hops];
        let ancestor = Self::resolve_path_to_node(ancestor_segments, context.document_root)
            .ok_or_else(|| OverseerError::FormulaError("Ancestor not found".to_string()))?;

        // Resolve remaining path against ancestor
        let mut current = ancestor;
        for seg in &remaining[..remaining.len().saturating_sub(1)] {
            // Navigate through named children
            if let Some(next) = current
                .get_accessible_children()
                .into_iter()
                .find_step(seg)
            {
                current = next;
            } else {
                return Err(OverseerError::FormulaError(format!(
                    "Path segment not found: {}",
                    seg
                )));
            }
        }
        // Final segment can be either a parameter key or a child node with value
        let last = remaining.last().unwrap();
        if let Some(val) = Self::param_before_child(current, last) {
            if let OverseerValue::Formula(formula_expr) = val {
                // Evaluate parameter formula on-demand at this node
                let mut p = ancestor_segments.to_vec();
                // include traversed segments to reach 'current'
                if !remaining.is_empty() {
                    p.extend(remaining[..remaining.len() - 1].iter().cloned());
                }
                let child_ctx =
                    EvaluationContext::new_with_current(current, p, context.document_root);
                return FormulaEvaluator::evaluate_formula(formula_expr, &child_ctx);
            }
            return Ok(val.clone());
        }
        if let Some(child) = current
            .get_accessible_children()
            .into_iter()
            .find_step(last)
        {
            // Return the child's effective value (supports fallback)
            let mut p = ancestor_segments.to_vec();
            if !remaining.is_empty() {
                p.extend(remaining[..remaining.len() - 1].iter().cloned());
            }
            p.push(step_name(last));
            return FormulaEvaluator::get_effective_value_for_node(
                child,
                &p,
                context.document_root,
            );
        }

        // `./` names the node's own, and nothing else will do: the looking further below is for
        // a `..` that lands short, and a `./` that does not find its field is simply wrong.
        if hops == 0 {
            return Err(OverseerError::FormulaError(format!(
                "Unknown field '{}' on this node",
                last
            )));
        }

        // A `..` that lands one level short of what it meant.
        //
        // `..` climbs one segment of the node path, and the path does not always have a segment
        // where the document has a container: a div with no name of its own is looked through,
        // by the resolver and by every address. So `../has_deadline`, written from a field that
        // sits inside such a div, climbs to the div rather than to the record - and the name it
        // wants is the div's sibling, not its child.
        //
        // Climbing further, looking only at each ancestor's own children, answers that for what
        // it costs to look. The search below answers it as well, by walking every descendant of
        // every ancestor in turn, and that is what it cost: on tasks.os, 1,085 reads out of
        // 50,382 arrived here and took 18% of the whole open - two thirds of a second on a
        // document that opened in 1.2. Answering them by climbing takes the open to 0.8.
        //
        // It is also the more careful answer of the two, and that is worth more than the time:
        // a descendant with the right name may belong to something else entirely, while a
        // child of an ancestor is what somebody writing `../` meant. Nearest first, so the
        // record's own field wins over a field of whatever holds the record.
        let what = || format!("{} from {}", path.join("/"), context.node_path.join("/"));
        let mut up = ancestor_segments.len();
        while up > 0 {
            let anc = &context.node_path[..up];
            if let Some(node) = Self::resolve_path_to_node(anc, context.document_root) {
                if let Some(child) = node
                    .get_accessible_children()
                    .into_iter()
                    .find_step(last)
                    .filter(|_| crate::lookup::may(crate::lookup::Fallback::ClimbPastOneStep, what))
                {
                    let mut reached = anc.to_vec();
                    reached.push(step_name(last));
                    return FormulaEvaluator::get_effective_value_for_node(
                        child,
                        &reached,
                        context.document_root,
                    );
                }
            }
            up -= 1;
        }

        // Fallback: search upwards from ancestor for a descendant with this name
        let mut end = ancestor_segments.len();
        while end > 0 {
            let anc = &context.node_path[..end];
            if let Some(node) = Self::resolve_path_to_node(anc, context.document_root) {
                if let Some(v) = Self::find_value_by_name_deep(node, last)
                    .filter(|_| crate::lookup::may(crate::lookup::Fallback::BelowAncestors, what))
                {
                    return Ok(v);
                }
            }
            end -= 1;
        }

        Err(OverseerError::FormulaError(format!(
            "Unknown field '{}' at target path",
            last
        )))
    }

    /// Resolve a path reference with parameter extraction like ../field.color
    fn resolve_path_param(
        path: &[String],
        param: &str,
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        debug_evaluator!(
            "[EVAL] resolve_path_param {:?}.{} at {:?}",
            path,
            param,
            context.node_path
        );
        if path.is_empty() {
            return Err(OverseerError::FormulaError(
                "Empty path for param extraction".to_string(),
            ));
        }
        // Current-container anchored path: ["/", seg1, seg2, ...] (nearest ancestor containing seg1)
        if path[0] == "/" {
            let segments = &path[1..];
            if segments.is_empty() {
                return Err(OverseerError::FormulaError(
                    "Path missing target after / for param".to_string(),
                ));
            }
            // Find nearest ancestor containing first segment
            let mut start = context.current_node;
            let mut p = context.node_path.clone();
            let first = &segments[0];
            let mut end = context.node_path.len();
            let mut found = false;
            while end > 0 {
                if let Some(candidate) = Self::resolve_path_to_node(
                    &context.node_path[..end].to_vec(),
                    context.document_root,
                ) {
                    if candidate
                        .get_accessible_children()
                        .into_iter()
                        .find_step(first).is_some()
                    {
                        start = candidate;
                        p = context.node_path[..end].to_vec();
                        found = true;
                        break;
                    }
                }
                end -= 1;
            }
            let mut skip_first = false;
            if !found {
                if let Some(root_match) = FormulaEvaluator::top_level(context.document_root).find_step(first) {
                    start = root_match;
                    p = vec![first.clone()];
                    skip_first = true;
                    debug_evaluator!(
                        "[EVAL] '/' absolute base {:?} for param chosen at root for first seg '{}'",
                        p,
                        first
                    );
                }
            }
            let mut node = start;
            let start_idx = if skip_first { 1 } else { 0 };
            for seg in &segments[start_idx..] {
                if let Some(next) = node
                    .get_accessible_children()
                    .into_iter()
                    .find_step(seg)
                {
                    p.push(step_name(seg));
                    node = next;
                } else {
                    return Err(OverseerError::FormulaError(format!(
                        "Path segment not found: {}",
                        seg
                    )));
                }
            }
            if let Some(v) = Self::get_effective_param(&node.parameters, param) {
                if let OverseerValue::Formula(formula_expr) = v {
                    let child_ctx =
                        EvaluationContext::new_with_current(node, p, context.document_root);
                    return FormulaEvaluator::evaluate_formula(formula_expr, &child_ctx);
                }
                return Ok(Self::value_for_param_extraction(v));
            }
            return Err(OverseerError::FormulaError(format!(
                "Parameter '{}' not found on node",
                param
            )));
        }
        // Identifier-based path from nearest ancestor
        if Self::steps_up(path).is_none() {
            // Variable-anchored: start from bound node if available
            if let Some(BoundValue::Node(start, list)) = context.var_bindings.get(&path[0]) {
                let mut node = *start;
                let mut ok = true;
                for seg in path.iter().skip(1) {
                    if let Some(next) = node
                        .get_accessible_children()
                        .into_iter()
                        .find_step(seg)
                    {
                        node = next;
                    } else {
                        ok = false;
                        break;
                    }
                }
                // Not found where it was said to be, it is looked for anywhere in the entry.
                Self::note_read_through(list, if ok { &path[1..] } else { &[] });
                if ok {
                    if let Some(v) = Self::get_effective_param(&node.parameters, param) {
                        if let OverseerValue::Formula(formula_expr) = v {
                            let child_ctx = EvaluationContext::new_with_current(
                                node,
                                context.node_path.clone(),
                                context.document_root,
                            );
                            return FormulaEvaluator::evaluate_formula(formula_expr, &child_ctx);
                        }
                        return Ok(Self::value_for_param_extraction(v));
                    }
                } else if path.len() == 2 {
                    // Deep-search under the bound node for the single target segment
                    let target = &path[1];
                    let found_node = Self::find_node_by_name_deep(*start, target).filter(|_| {
                        crate::lookup::may(crate::lookup::Fallback::BelowBoundNode, || format!("{}.{} from {}", path.join("/"), param, context.node_path.join("/")))
                    });
                    if let Some(found_node) = found_node {
                        if let Some(v) = Self::get_effective_param(&found_node.parameters, param) {
                            if let OverseerValue::Formula(formula_expr) = v {
                                let child_ctx = EvaluationContext::new_with_current(
                                    found_node,
                                    context.node_path.clone(),
                                    context.document_root,
                                );
                                return FormulaEvaluator::evaluate_formula(
                                    formula_expr,
                                    &child_ctx,
                                );
                            }
                            return Ok(Self::value_for_param_extraction(v));
                        }
                    }
                }
                return Err(OverseerError::FormulaError(format!(
                    "Parameter '{}' not found on node",
                    param
                )));
            }
            let mut end = context.node_path.len();
            while end > 0 {
                let anc_path = &context.node_path[..end];
                if let Some(mut node) =
                    FormulaEvaluator::resolve_path_to_node(anc_path, context.document_root)
                {
                    let mut ok = true;
                    for seg in path {
                        if let Some(next) = node
                            .get_accessible_children()
                            .into_iter()
                            .find_step(seg)
                        {
                            node = next;
                        } else {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        if let Some(v) = Self::get_effective_param(&node.parameters, param) {
                            if let OverseerValue::Formula(formula_expr) = v {
                                let mut p = anc_path.to_vec();
                                p.extend(path.iter().cloned());
                                let child_ctx = EvaluationContext::new_with_current(
                                    node,
                                    p,
                                    context.document_root,
                                );
                                return FormulaEvaluator::evaluate_formula(
                                    formula_expr,
                                    &child_ctx,
                                );
                            }
                            return Ok(Self::value_for_param_extraction(v));
                        }
                        // If parameter not found, error
                        return Err(OverseerError::FormulaError(format!(
                            "Parameter '{}' not found on node",
                            param
                        )));
                    }
                }
                end -= 1;
            }
            return Err(OverseerError::FormulaError(format!(
                "Path not found: {}.{}",
                path.join("/"),
                param
            )));
        }

        // ../ path, or ./ with no hops
        let (hops, idx) = Self::steps_up(path).ok_or_else(|| {
            OverseerError::FormulaError("Path must start with '..' or './'".to_string())
        })?;
        let remaining = &path[idx..];
        if context.node_path.len() < hops {
            return Err(OverseerError::FormulaError(
                "Path climbs above root".to_string(),
            ));
        }
        let ancestor_segments = &context.node_path[..context.node_path.len() - hops];
        let mut current = Self::resolve_path_to_node(ancestor_segments, context.document_root)
            .ok_or_else(|| OverseerError::FormulaError("Ancestor not found".to_string()))?;
        for seg in remaining {
            if let Some(next) = current
                .get_accessible_children()
                .into_iter()
                .find_step(seg)
            {
                current = next;
            } else {
                return Err(OverseerError::FormulaError(format!(
                    "Path segment not found: {}",
                    seg
                )));
            }
        }
        if let Some(v) = Self::get_effective_param(&current.parameters, param) {
            if let OverseerValue::Formula(formula_expr) = v {
                let mut p = ancestor_segments.to_vec();
                p.extend(remaining.iter().cloned());
                let child_ctx = EvaluationContext::new(p, context.document_root);
                return FormulaEvaluator::evaluate_formula(formula_expr, &child_ctx);
            }
            return Ok(Self::value_for_param_extraction(v));
        }
        Err(OverseerError::FormulaError(format!(
            "Parameter '{}' not found on node",
            param
        )))
    }

    /// For parameter extraction, convert complex visual types to String for text fields
    fn value_for_param_extraction(v: &OverseerValue) -> OverseerValue {
        match v {
            OverseerValue::Color(color) => OverseerValue::String(color.to_string()),
            OverseerValue::CssSize(size) => OverseerValue::String(size.to_string()),
            _ => v.clone(),
        }
    }

    /// Apply a binary operator to two values
    fn apply_binary_operator(
        left: &OverseerValue,
        operator: &BinaryOperator,
        right: &OverseerValue,
    ) -> Result<OverseerValue, OverseerError> {
        // Boolean operators handled in evaluate_expression for short-circuit
        if matches!(operator, BinaryOperator::And | BinaryOperator::Or) {
            unreachable!("Boolean ops handled earlier")
        }
        // For comparisons, use rich comparison semantics
        if matches!(
            operator,
            BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::LessThan
                | BinaryOperator::LessThanOrEqual
                | BinaryOperator::GreaterThan
                | BinaryOperator::GreaterThanOrEqual
        ) {
            use std::cmp::Ordering;
            let ord = Self::compare_values(left, right)?;
            let res = match operator {
                BinaryOperator::Equal => OverseerValue::Boolean(ord == Ordering::Equal),
                BinaryOperator::NotEqual => OverseerValue::Boolean(ord != Ordering::Equal),
                BinaryOperator::LessThan => OverseerValue::Boolean(ord == Ordering::Less),
                BinaryOperator::LessThanOrEqual => {
                    OverseerValue::Boolean(ord == Ordering::Less || ord == Ordering::Equal)
                }
                BinaryOperator::GreaterThan => OverseerValue::Boolean(ord == Ordering::Greater),
                BinaryOperator::GreaterThanOrEqual => {
                    OverseerValue::Boolean(ord == Ordering::Greater || ord == Ordering::Equal)
                }
                _ => unreachable!(),
            };
            return Ok(res);
        }

        // `+` joins text. The test is whether a side cannot be read as a number, not whether it
        // is a string: values often reach a formula as strings that hold numbers, and "5" + "3"
        // has always been 8. A side that is nothing joins as nothing, since a field not yet
        // filled in is ordinary; nothing added to a number stays the error it was.
        if matches!(operator, BinaryOperator::Add) {
            let is_text = |v: &OverseerValue| match v {
                OverseerValue::String(s) | OverseerValue::Date(s) | OverseerValue::Timestamp(s) => {
                    s.parse::<f64>().is_err()
                }
                _ => false,
            };
            if is_text(left) || is_text(right) {
                return Ok(OverseerValue::String(
                    Self::value_to_string(left) + &Self::value_to_string(right),
                ));
            }
        }

        // For arithmetic, convert both to numbers
        let left_num = Self::value_to_number(left)?;
        let right_num = Self::value_to_number(right)?;

        let result = match operator {
            BinaryOperator::Add => OverseerValue::Float(left_num + right_num),
            BinaryOperator::Subtract => OverseerValue::Float(left_num - right_num),
            BinaryOperator::Multiply => OverseerValue::Float(left_num * right_num),
            BinaryOperator::Divide => {
                if right_num == 0.0 {
                    return Err(OverseerError::FormulaError("Division by zero".to_string()));
                }
                OverseerValue::Float(left_num / right_num)
            }
            // What is left over. Rust's `%` keeps the sign of the left operand, as C does and
            // as every language a formula here is likely to be written by habit from does:
            // -1 % 3 is -1, not 2. Worth knowing before using it to pick one of three things.
            BinaryOperator::Modulo => {
                if right_num == 0.0 {
                    return Err(OverseerError::FormulaError("Modulo by zero".to_string()));
                }
                OverseerValue::Float(left_num % right_num)
            }
            BinaryOperator::Equal => OverseerValue::Boolean(left_num == right_num),
            BinaryOperator::NotEqual => OverseerValue::Boolean(left_num != right_num),
            BinaryOperator::LessThan => OverseerValue::Boolean(left_num < right_num),
            BinaryOperator::LessThanOrEqual => OverseerValue::Boolean(left_num <= right_num),
            BinaryOperator::GreaterThan => OverseerValue::Boolean(left_num > right_num),
            BinaryOperator::GreaterThanOrEqual => OverseerValue::Boolean(left_num >= right_num),
            BinaryOperator::And => {
                // Should have been handled earlier; fallback without short-circuit
                let lb = Self::value_to_bool(left)?;
                let rb = Self::value_to_bool(right)?;
                OverseerValue::Boolean(lb && rb)
            }
            BinaryOperator::Or => {
                let lb = Self::value_to_bool(left)?;
                let rb = Self::value_to_bool(right)?;
                OverseerValue::Boolean(lb || rb)
            }
        };

        // For arithmetic results, normalize integers if whole
        Ok(match result {
            OverseerValue::Float(f) => {
                if f.fract() == 0.0 && f >= i64::MIN as f64 && f <= i64::MAX as f64 {
                    OverseerValue::Integer(f as i64)
                } else {
                    OverseerValue::Float(f)
                }
            }
            other => other,
        })
    }

    /// The same comparison the formula language uses, for a caller putting things in order.
    ///
    /// Two values it cannot compare are called equal rather than refused, because the caller is
    /// sorting and a sort wants an answer for every pair.
    pub fn compare_for_sort(a: &OverseerValue, b: &OverseerValue) -> std::cmp::Ordering {
        Self::compare_values(a, b).unwrap_or(std::cmp::Ordering::Equal)
    }

    /// Compare values (numbers/strings/bools/dates/timestamps) with sensible defaults.
    fn compare_values(
        a: &OverseerValue,
        b: &OverseerValue,
    ) -> Result<std::cmp::Ordering, OverseerError> {
        use std::cmp::Ordering;
        Ok(match (a, b) {
            (OverseerValue::Integer(x), OverseerValue::Integer(y)) => x.cmp(y),
            (OverseerValue::Float(x), OverseerValue::Float(y)) => {
                x.partial_cmp(y).unwrap_or(Ordering::Equal)
            }
            (OverseerValue::Integer(x), OverseerValue::Float(y)) => {
                (*x as f64).partial_cmp(y).unwrap_or(Ordering::Equal)
            }
            (OverseerValue::Float(x), OverseerValue::Integer(y)) => {
                x.partial_cmp(&(*y as f64)).unwrap_or(Ordering::Equal)
            }
            (OverseerValue::String(x), OverseerValue::String(y)) => x.cmp(y),
            (OverseerValue::Boolean(x), OverseerValue::Boolean(y)) => x.cmp(y),
            (OverseerValue::Date(x), OverseerValue::Date(y)) => x.cmp(y),
            (OverseerValue::Timestamp(x), OverseerValue::Timestamp(y)) => x.cmp(y),
            // Mixed date/timestamp: coerce date to start-of-day timestamp
            (OverseerValue::Date(x), OverseerValue::Timestamp(y)) => {
                Self::date_to_timestamp(x).cmp(y)
            }
            (OverseerValue::Timestamp(x), OverseerValue::Date(y)) => {
                x.cmp(&Self::date_to_timestamp(y))
            }
            // Fallback to string representations
            _ => Self::value_to_string(a).cmp(&Self::value_to_string(b)),
        })
    }

    fn date_to_timestamp(date: &str) -> String {
        if date.contains('T') {
            return date.to_string();
        }
        format!("{}T00:00:00Z", date)
    }

    /// Convert an OverseerValue to a number for arithmetic/comparisons
    fn value_to_number(value: &OverseerValue) -> Result<f64, OverseerError> {
        match value {
            OverseerValue::Null => Err(OverseerError::FormulaError(
                "Cannot convert null to number".to_string(),
            )),
            OverseerValue::Integer(i) => Ok(*i as f64), // i64
            OverseerValue::Float(f) => Ok(*f),
            OverseerValue::String(s) => s.parse::<f64>().map_err(|_| {
                OverseerError::FormulaError(format!("Cannot convert '{}' to number", s))
            }),
            _ => Err(OverseerError::FormulaError(
                "Cannot convert value to number".to_string(),
            )),
        }
    }

    /// Convert an OverseerValue to boolean for logical operations
    fn value_to_bool(value: &OverseerValue) -> Result<bool, OverseerError> {
        match value {
            OverseerValue::Null => Ok(false),
            OverseerValue::Boolean(b) => Ok(*b),
            OverseerValue::Integer(i) => Ok(*i != 0),
            OverseerValue::Float(f) => Ok(*f != 0.0),
            OverseerValue::String(s) => {
                let sl = s.to_lowercase();
                if sl == "true" {
                    Ok(true)
                } else if sl == "false" {
                    Ok(false)
                } else if let Ok(n) = s.parse::<f64>() {
                    Ok(n != 0.0)
                } else {
                    Ok(!s.is_empty())
                } // treat non-empty strings as true, empty as false
            }
            OverseerValue::Date(d) => Ok(!d.is_empty()),
            OverseerValue::Timestamp(ts) => Ok(!ts.is_empty()),
            _ => Err(OverseerError::FormulaError(
                "Cannot convert value to bool".to_string(),
            )),
        }
    }

    /// Evaluate a function call
    fn evaluate_function_call(
        name: &str,
        args: &[FormulaExpression],
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        match name {
            "today" => {
                if !args.is_empty() {
                    return Err(OverseerError::FormulaError(
                        "today() function takes no arguments".to_string(),
                    ));
                }
                let local_dt: DateTime<Local> = DateTime::<Local>::from(Self::now_utc());
                let today = local_dt.format("%Y-%m-%d").to_string();
                Ok(OverseerValue::Date(today))
            }
            "now" => {
                if !args.is_empty() {
                    return Err(OverseerError::FormulaError(
                        "now() takes no arguments".to_string(),
                    ));
                }
                let now = Self::now_utc().to_rfc3339();
                Ok(OverseerValue::Timestamp(now))
            }
            // fresh_key(list, ...): a short code that no entry of the given keyed lists holds as
            // its key - what an add form offers as the id of the next entry.
            //
            // Made from the keys already used rather than at random: a formula is resolved again
            // and again, and a random code would change under the cursor on every pass. Derived
            // like this it stays put while the lists do, and moves on once an add changes them.
            "fresh_key" => {
                if args.is_empty() {
                    return Err(OverseerError::FormulaError(
                        "fresh_key(list, ...) takes at least one keyed list".to_string(),
                    ));
                }
                let mut used: Vec<String> = Vec::new();
                for arg in args {
                    let list = Self::eval_expr_to_node(arg, context).ok_or_else(|| {
                        OverseerError::FormulaError(
                            "fresh_key: each argument must be a list".to_string(),
                        )
                    })?;
                    let Some(OverseerValue::String(key_field)) = list.parameters.get("key") else {
                        return Err(OverseerError::FormulaError(
                            "fresh_key: each list must declare a key".to_string(),
                        ));
                    };
                    for entry in list.get_accessible_children() {
                        // Read as a keyed lookup reads it, without reaching the entry: an entry a
                        // window left unworked writes its key itself.
                        let key = Self::key_of(entry, key_field).and_then(Self::value_of_node);
                        if let Some(key) = key {
                            used.push(Self::value_to_string(&key));
                        }
                    }
                    // And those of the parts it has not read, from their summaries.
                    if crate::parts::leaves_parts_unread(list) {
                        match Self::unread_keys(list, key_field, context) {
                            Ok(keys) => used.extend(keys),
                            Err(_) => crate::resolver::note_missed_under(list),
                        }
                    }
                }
                used.sort();
                used.dedup();
                Self::fresh_code(&used).map(OverseerValue::String).ok_or_else(|| {
                    OverseerError::FormulaError("fresh_key: no free code left".to_string())
                })
            }
            // days_since(ts): returns whole days between now() and the given timestamp/date/string
            "days_since" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(
                        "days_since(x) takes exactly 1 argument".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                if let Some(ts) = Self::to_utc(&val) {
                    let now = Self::now_utc();
                    let dur = now.signed_duration_since(ts);
                    let days = dur.num_days();
                    Ok(OverseerValue::Integer(days))
                } else {
                    Err(OverseerError::FormulaError(
                        "days_since: unable to parse timestamp/date".to_string(),
                    ))
                }
            }
            // minutes_since(ts): the same as days_since, at the resolution a deadline needs.
            //
            // `days_since` truncates toward zero, so three hours late and three hours early
            // both come out 0 and neither can be told from the other. A deadline is exactly
            // the question that turns on which side of zero you are.
            //
            // Negative in the future, which is what makes `minutes_since(due) > 0` read as
            // "overdue" rather than needing a second function to say the opposite.
            "minutes_since" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(
                        "minutes_since(x) takes exactly 1 argument".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                match Self::to_utc(&val) {
                    Some(ts) => {
                        let now = Self::now_utc();
                        Ok(OverseerValue::Integer(
                            now.signed_duration_since(ts).num_minutes(),
                        ))
                    }
                    None => Err(OverseerError::FormulaError(
                        "minutes_since: unable to parse timestamp/date".to_string(),
                    )),
                }
            }
            // date_add_hours(x, n): a deadline an interval after something, where the interval
            // is shorter than a day. `n` may be fractional, so half an hour is 0.5 and there is
            // no need for a third function to say it in minutes.
            "date_add_hours" => {
                if args.len() != 2 {
                    return Err(OverseerError::FormulaError(
                        "date_add_hours(x, n) takes exactly 2 arguments".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let hours = match Self::evaluate_expression(&args[1], context)? {
                    OverseerValue::Integer(i) => i as f64,
                    OverseerValue::Float(f) => f,
                    OverseerValue::String(ref s) => s.parse::<f64>().map_err(|_| {
                        OverseerError::FormulaError("date_add_hours: n must be a number".into())
                    })?,
                    _ => {
                        return Err(OverseerError::FormulaError(
                            "date_add_hours: n must be a number".to_string(),
                        ))
                    }
                };
                match Self::to_utc(&val) {
                    Some(dt) => {
                        // To the second, so that `date_add_hours(now(), 10 / 3600)` is ten
                        // seconds from now - what `set_now_ts`'s offset gave.
                        let seconds = (hours * 3600.0).round() as i64;
                        Ok(OverseerValue::Timestamp(
                            (dt + chrono::Duration::seconds(seconds)).to_rfc3339(),
                        ))
                    }
                    None => Err(OverseerError::FormulaError(
                        "date_add_hours: unable to parse timestamp/date".to_string(),
                    )),
                }
            }
            // date_add_days(x, n): add n days to a Date (YYYY-MM-DD) or Timestamp (RFC3339)
            "date_add_days" => {
                if args.len() != 2 {
                    return Err(OverseerError::FormulaError(
                        "date_add_days(x, n) takes exactly 2 arguments".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let days_val = Self::evaluate_expression(&args[1], context)?;
                let n_days: i64 = match days_val {
                    OverseerValue::Integer(i) => i,
                    OverseerValue::Float(f) => f as i64,
                    OverseerValue::String(ref s) => s.parse::<i64>().map_err(|_| {
                        OverseerError::FormulaError("date_add_days: n must be integer".to_string())
                    })?,
                    _ => {
                        return Err(OverseerError::FormulaError(
                            "date_add_days: n must be integer".to_string(),
                        ))
                    }
                };
                match val {
                    OverseerValue::Date(ref d) => {
                        let nd =
                            chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| {
                                OverseerError::FormulaError(
                                    "date_add_days: invalid date".to_string(),
                                )
                            })?;
                        let nd2 = nd + chrono::Duration::days(n_days);
                        Ok(OverseerValue::Date(nd2.format("%Y-%m-%d").to_string()))
                    }
                    OverseerValue::Timestamp(ref ts) | OverseerValue::String(ref ts) => {
                        // A bare date stays a date: adding a day to "2026-08-12" should not
                        // hand back an instant with a midnight in it.
                        if let Ok(nd) = chrono::NaiveDate::parse_from_str(ts.trim(), "%Y-%m-%d") {
                            let nd2 = nd + chrono::Duration::days(n_days);
                            return Ok(OverseerValue::Date(nd2.format("%Y-%m-%d").to_string()));
                        }
                        match Self::to_utc(&val) {
                            Some(dt) => Ok(OverseerValue::Timestamp(
                                (dt + chrono::Duration::days(n_days)).to_rfc3339(),
                            )),
                            None => Err(OverseerError::FormulaError(
                                "date_add_days: unable to parse timestamp/date".to_string(),
                            )),
                        }
                    }
                    _ => Err(OverseerError::FormulaError(
                        "date_add_days: unsupported argument type".to_string(),
                    )),
                }
            }
            // same_day(a, b): true if both timestamps/dates fall on the same calendar day (local time for timestamps)
            "same_day" => {
                if args.len() != 2 {
                    return Err(OverseerError::FormulaError(
                        "same_day(a, b) takes exactly 2 arguments".to_string(),
                    ));
                }
                let a = Self::evaluate_expression(&args[0], context)?;
                let b = Self::evaluate_expression(&args[1], context)?;
                if let (Some(da), Some(db)) = (Self::to_local_date(&a), Self::to_local_date(&b)) {
                    Ok(OverseerValue::Boolean(da == db))
                } else {
                    Err(OverseerError::FormulaError(
                        "same_day: unable to parse arguments as date/timestamp".to_string(),
                    ))
                }
            }
            // Which day of the week, of the month, or which month a date falls on.
            //
            // Enough to say "every Tuesday" or "the 7th of each month" in a formula, which
            // durations cannot express: months and years are not a fixed number of days, and
            // there is no modulo operator to derive a weekday from one.
            //
            // Weekdays are 1-7 from Monday, as ISO numbers them and as people say them.
            // Months are 1-12. Both read the date the way `same_day` does, in local time, so
            // "is it Tuesday" and "is it still the same day" never disagree about where a
            // midnight falls.
            // random(seed, ..., n): a whole number from 0 to n-1, fixed by its seed.
            //
            // Seeded rather than drawn for the same reason fresh_key is derived: a formula is
            // resolved again and again, and a number drawn afresh on every pass would change under
            // the cursor. A guarded timestamp that an action sets is the seed when a new draw is
            // wanted. The hash is written out here, not taken from the standard library, whose
            // hasher may change between releases: the same seed has to give the same number on
            // the server, the desktop app, and after an upgrade.
            "random" => {
                if args.len() < 2 {
                    return Err(OverseerError::FormulaError(
                        "random(seed, ..., n) takes a seed and n".to_string(),
                    ));
                }
                let (seed_args, n_arg) = args.split_at(args.len() - 1);
                let n = match Self::evaluate_expression(&n_arg[0], context)? {
                    OverseerValue::Integer(i) => i,
                    OverseerValue::Float(f) if f.is_finite() && f.fract() == 0.0 => f as i64,
                    _ => 0,
                };
                if n <= 0 {
                    return Err(OverseerError::FormulaError(
                        "random(seed, ..., n): n must be a whole number above 0".to_string(),
                    ));
                }
                let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
                let mut feed = |bytes: &[u8]| {
                    for b in bytes {
                        hash ^= *b as u64;
                        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                    }
                };
                for arg in seed_args {
                    // Each part goes in with its kind and a separator, so ("ab", "c") and
                    // ("a", "bc") are different seeds, and so are 1 and "1". A whole float is
                    // the integer it equals: `column() + 1` comes out of arithmetic as a float.
                    let (kind, text) = match Self::evaluate_expression(arg, context)? {
                        OverseerValue::Integer(i) => (b'n', i.to_string()),
                        OverseerValue::Float(f) if f.is_finite() && f.fract() == 0.0 => {
                            (b'n', (f as i64).to_string())
                        }
                        OverseerValue::Float(f) => (b'f', f.to_string()),
                        // Text is text whatever its field is typed: a timestamp read through a
                        // path may reach a formula as a string.
                        OverseerValue::String(s)
                        | OverseerValue::Date(s)
                        | OverseerValue::Timestamp(s) => (b's', s),
                        OverseerValue::Boolean(b) => (b'b', b.to_string()),
                        OverseerValue::Null => {
                            return Err(OverseerError::FormulaError(
                                "random: a part of the seed has no value".to_string(),
                            ))
                        }
                        other => (b'o', format!("{:?}", other)),
                    };
                    feed(&[kind]);
                    feed(text.as_bytes());
                    feed(&[0]);
                }
                // FNV leaves its low bits poorly mixed; splitmix64's finaliser spreads them
                // before the remainder takes them.
                let mut z = hash;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                z ^= z >> 31;
                Ok(OverseerValue::Integer((z % n as u64) as i64))
            }
            // column() and row(): the place of the grid cell the formula is in, from 0, as `at()`
            // takes it - so a cell made from a template can reach its neighbours. A cell's name is
            // its place, and it is a step of every path under it; the nearest cell wins.
            "column" | "row" => {
                if !args.is_empty() {
                    return Err(OverseerError::FormulaError(format!(
                        "{}() takes no arguments - a grid's own {}(n) is called on the grid",
                        name, name
                    )));
                }
                let path = &context.node_path;
                for i in (1..path.len()).rev() {
                    let Some((column, row)) = crate::addressing::cell_place(&path[i]) else {
                        continue;
                    };
                    let in_a_grid = Self::resolve_path_to_node(&path[..i], context.document_root)
                        .is_some_and(|parent| parent.node_type == "grid");
                    if in_a_grid {
                        let place = if name == "column" { column } else { row };
                        return Ok(OverseerValue::Integer(place as i64));
                    }
                }
                Err(OverseerError::FormulaError(format!(
                    "{}() is only for a formula inside a grid's cell",
                    name
                )))
            }
            // index(): the place of the array element the formula is in, from 0, as `at()` takes
            // it - the array's own `column()`.
            "index" => {
                if !args.is_empty() {
                    return Err(OverseerError::FormulaError(
                        "index() takes no arguments".to_string(),
                    ));
                }
                let path = &context.node_path;
                for i in (1..path.len()).rev() {
                    let Some(place) = crate::addressing::element_place(&path[i]) else {
                        continue;
                    };
                    let in_an_array = Self::resolve_path_to_node(&path[..i], context.document_root)
                        .is_some_and(|parent| parent.node_type == "array");
                    if in_an_array {
                        return Ok(OverseerValue::Integer(place as i64));
                    }
                }
                Err(OverseerError::FormulaError(
                    "index() is only for a formula inside an array's element".to_string(),
                ))
            }
            // date(): the day of the calendar cell the formula is in, the date `at()` takes - a
            // calendar's own `index()`.
            "date" => {
                if !args.is_empty() {
                    return Err(OverseerError::FormulaError(
                        "date() takes no arguments".to_string(),
                    ));
                }
                let path = &context.node_path;
                for i in (1..path.len()).rev() {
                    let Some(day) = crate::addressing::date_of(&path[i]) else {
                        continue;
                    };
                    let in_a_calendar = Self::resolve_path_to_node(&path[..i], context.document_root)
                        .is_some_and(|parent| parent.node_type == "calendar");
                    if in_a_calendar {
                        return Ok(OverseerValue::Date(crate::addressing::date_name(day)));
                    }
                }
                Err(OverseerError::FormulaError(
                    "date() is only for a formula inside a calendar's cell".to_string(),
                ))
            }
            // depth(): how deep in its tree the entry the formula is in stands, 0 at the top -
            // for a list drawn with `tree=`, in either of its shapes.
            "depth" => {
                if !args.is_empty() {
                    return Err(OverseerError::FormulaError(
                        "depth() takes no arguments".to_string(),
                    ));
                }
                Self::depth_in_tree(context)
            }
            // The period a moment falls in, as text that sorts in time order: what a list's parts
            // are keyed on, and anything else grouped by day, week, month or year.
            "day" | "week" | "month" | "year" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(format!(
                        "{}(x) takes exactly 1 argument",
                        name
                    )));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let date = Self::to_local_date(&val).ok_or_else(|| {
                    OverseerError::FormulaError(format!(
                        "{}: unable to parse argument as date/timestamp",
                        name
                    ))
                })?;
                use chrono::Datelike;
                let text = match name {
                    "day" => date.format("%Y-%m-%d").to_string(),
                    // The ISO week, numbered within the ISO year it belongs to: the last days of
                    // December can be week 1 of the next year, and the first days of January the
                    // last week of the one before.
                    "week" => {
                        let week = date.iso_week();
                        format!("{:04}-W{:02}", week.year(), week.week())
                    }
                    "month" => date.format("%Y-%m").to_string(),
                    _ => format!("{:04}", date.year()),
                };
                Ok(OverseerValue::String(text))
            }
            "weekday" | "day_of_month" | "month_of" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(format!(
                        "{}(x) takes exactly 1 argument",
                        name
                    )));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let date = Self::to_local_date(&val).ok_or_else(|| {
                    OverseerError::FormulaError(format!(
                        "{}: unable to parse argument as date/timestamp",
                        name
                    ))
                })?;
                use chrono::Datelike;
                let n = match name {
                    "weekday" => date.weekday().num_days_from_monday() as i64 + 1,
                    "day_of_month" => date.day() as i64,
                    _ => date.month() as i64,
                };
                Ok(OverseerValue::Integer(n))
            }
            // An instant as a plain number, so instants can be ordered.
            //
            // Every other date function here answers "how long ago?", which means it answers
            // differently every minute. That is right for a countdown and wrong for a sort:
            // `sort-by` sorts ascending only, so putting the newest thing first means negating
            // something - and negating `minutes_since` gives every entry of a history a key
            // that moves with the clock. Sorting a 60-entry history that way put 209 changes
            // and 99 KB into the delta of every interaction that touched nothing near it,
            // against 38 and 16 KB without it.
            //
            // This depends on the instant alone, so it never changes and never shows up in a
            // delta.
            //
            // Milliseconds, because equal keys fall back to the order the file holds -
            // which is oldest first, so anything that ties reads backwards. Minutes tied
            // two items bought in one turn; seconds still tied three bought in the same
            // second, fifteen milliseconds apart. Nothing a person or a bot records lands
            // twice in one millisecond, and the key costs no more for being large.
            "millis_since_epoch" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(
                        "millis_since_epoch(x) takes exactly 1 argument".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let instant = Self::to_utc(&val).ok_or_else(|| {
                    OverseerError::FormulaError(
                        "millis_since_epoch: unable to parse argument as date/timestamp"
                            .to_string(),
                    )
                })?;
                Ok(OverseerValue::Integer(instant.timestamp_millis()))
            }
            // Minutes since local midnight: the clock on the wall, as a number that compares.
            //
            // The one thing the calendar functions could not say. A rule can ask what day it
            // is and how long ago something happened, but not what time it is now - so "every
            // morning at 07:30" had nowhere to live, and the nearest workaround,
            // `minutes_since(today())`, is wrong in a way that looks right: `today()` is a
            // local date, `to_utc` reads a bare date as midnight UTC, and `now()` is UTC - so
            // it answers with UTC time of day. Four hours early in Tbilisi, every day, and
            // fine on the machine of anyone who happens to live at Greenwich.
            //
            // Local, like `weekday` and `same_day`, so a rule that fires "on Tuesday at 07:30"
            // cannot disagree with itself about which of those comes first.
            "minutes_of_day" => {
                if args.len() != 1 {
                    return Err(OverseerError::FormulaError(
                        "minutes_of_day(x) takes exactly 1 argument".to_string(),
                    ));
                }
                let val = Self::evaluate_expression(&args[0], context)?;
                let instant = Self::to_utc(&val).ok_or_else(|| {
                    OverseerError::FormulaError(
                        "minutes_of_day: unable to parse argument as date/timestamp".to_string(),
                    )
                })?;
                use chrono::Timelike;
                let local = instant.with_timezone(&chrono::Local);
                Ok(OverseerValue::Integer(
                    local.hour() as i64 * 60 + local.minute() as i64,
                ))
            }
            _ => Err(OverseerError::FormulaError(format!(
                "Unknown function: {}",
                name
            ))),
        }
    }

    /// An instant, however it was written.
    ///
    /// One parser for every date function, because they were three and they disagreed.
    /// `same_day` read "2026-08-12T09:17:00" quite happily while `days_since` refused it, so a
    /// task written by the bot sorted by a date the document could not subtract - and reported
    /// "invalid formula error" in the one field a person actually looks at. Whether a string is
    /// a timestamp is not a question two functions in the same document may answer differently.
    ///
    /// Accepted: RFC3339; a space in place of the `T`; a trailing `Z`; no zone at all; and a
    /// bare date, which is midnight.
    ///
    /// With no zone the instant is taken as UTC. It is genuinely ambiguous - someone writing a
    /// wall-clock time usually means their own - but UTC is what `same_day` has always assumed,
    /// and a silent change of meaning is worse than a documented guess. Anything writing a
    /// timestamp should include the offset; the guides say so.
    pub(crate) fn to_utc(v: &OverseerValue) -> Option<chrono::DateTime<chrono::Utc>> {
        use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
        let text = match v {
            OverseerValue::Date(d) => d,
            OverseerValue::Timestamp(ts) | OverseerValue::String(ts) => ts,
            _ => return None,
        };
        let txt = text.trim();
        if let Ok(dt) = DateTime::parse_from_rfc3339(txt) {
            return Some(dt.with_timezone(&Utc));
        }
        let mut patched = txt.replace('T', " ");
        if patched.ends_with('Z') {
            patched = patched.trim_end_matches('Z').trim_end().to_string();
        }
        for fmt in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
            if let Ok(ndt) = NaiveDateTime::parse_from_str(&patched, fmt) {
                return Some(DateTime::<Utc>::from_naive_utc_and_offset(ndt, Utc));
            }
        }
        let nd = NaiveDate::parse_from_str(txt, "%Y-%m-%d").ok()?;
        Some(DateTime::<Utc>::from_naive_utc_and_offset(
            nd.and_hms_opt(0, 0, 0)?,
            Utc,
        ))
    }

    /// A date value as a local calendar date, however it was written.
    ///
    /// Timestamps are instants and dates are not, so turning one into the other needs a
    /// timezone; local is the one the person reading the document lives in.
    ///
    /// A bare date is taken as written rather than run through UTC and back: "2026-08-12" is
    /// the 12th to whoever wrote it, and west of Greenwich the round trip would make it the
    /// 11th.
    fn to_local_date(v: &OverseerValue) -> Option<chrono::NaiveDate> {
        use chrono::{DateTime, Local, NaiveDate};
        if let OverseerValue::Date(d) = v {
            return NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").ok();
        }
        if let OverseerValue::Timestamp(ts) | OverseerValue::String(ts) = v {
            if let Ok(nd) = NaiveDate::parse_from_str(ts.trim(), "%Y-%m-%d") {
                return Some(nd);
            }
        }
        Self::to_utc(v).map(|dt| DateTime::<Local>::from(dt).date_naive())
    }
}

impl FormulaEvaluator {
    fn value_to_string(v: &OverseerValue) -> String {
        match v {
            OverseerValue::Null => "".to_string(),
            OverseerValue::Integer(i) => i.to_string(),
            OverseerValue::Float(f) => f.to_string(),
            OverseerValue::String(s) => s.clone(),
            OverseerValue::Boolean(b) => b.to_string(),
            OverseerValue::Date(d) => d.clone(),
            OverseerValue::Timestamp(ts) => ts.clone(),
            OverseerValue::Color(c) => c.to_string(),
            OverseerValue::CssSize(s) => s.to_string(),
            OverseerValue::BorderStyle(s) => s.to_string(),
            OverseerValue::Formula(s) => s.clone(),
            OverseerValue::Template(s) => s.clone(),
        }
    }

    /// Four letters and digits that none of `used` (sorted) is, picked by a hash of them.
    ///
    /// FNV-1a written out rather than the standard hasher, whose output Rust does not promise to
    /// keep between versions - an upgrade would otherwise change every suggestion on the page.
    /// The alphabet leaves out 0, o, 1 and l, which read as one another.
    fn fresh_code(used: &[String]) -> Option<String> {
        const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
        fn fnv(hash: u64, bytes: &[u8]) -> u64 {
            bytes.iter().fold(hash, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
        }
        let mut seed = 0xcbf29ce484222325u64;
        for key in used {
            seed = fnv(seed, key.as_bytes());
            seed = fnv(seed, b"\n");
        }
        for attempt in 0u32..10_000 {
            let mut h = fnv(seed, &attempt.to_le_bytes());
            h ^= h >> 32;
            let mut code = String::with_capacity(4);
            for _ in 0..4 {
                code.push(ALPHABET[(h % ALPHABET.len() as u64) as usize] as char);
                h /= ALPHABET.len() as u64;
            }
            if used.binary_search(&code).is_err() {
                return Some(code);
            }
        }
        None
    }
}

impl<'a> EvaluationContext<'a> {
    /// Construct a basic context from the document root and a logical path.
    /// Note: current_node defaults to the first root node; parent_node is None.
    /// Resolver sets the correct current/parent when recursing.
    pub fn new(node_path: Vec<String>, document_root: &'a [OverseerNode]) -> Self {
        let (document_root, node_path) = Self::in_its_own_document(document_root, node_path);
        let current = document_root
            .first()
            .expect("document_root must not be empty when building EvaluationContext");
        // Resolve current node by following node_path from root when possible
        let resolved_current =
            FormulaEvaluator::resolve_path_to_node(&node_path, document_root).unwrap_or(current);
        Self {
            current_node: resolved_current,
            parent_node: None,
            document_root,
            node_path,
            var_bindings: std::collections::HashMap::new(),
        }
    }

    /// Construct a context using a direct reference to the current node.
    /// This avoids ambiguity when there are duplicate names under the same parent (e.g., template instances in lists).
    pub fn new_with_current(
        current_node: &'a OverseerNode,
        node_path: Vec<String>,
        document_root: &'a [OverseerNode],
    ) -> Self {
        let (document_root, node_path) = Self::in_its_own_document(document_root, node_path);
        Self {
            current_node,
            parent_node: None,
            document_root,
            node_path,
            var_bindings: std::collections::HashMap::new(),
        }
    }

    /// Construct a context with explicit parent reference.
    pub fn new_with_current_and_parent(
        current_node: &'a OverseerNode,
        parent_node: Option<&'a OverseerNode>,
        node_path: Vec<String>,
        document_root: &'a [OverseerNode],
    ) -> Self {
        let (document_root, node_path) = Self::in_its_own_document(document_root, node_path);
        Self {
            current_node,
            parent_node,
            document_root,
            node_path,
            var_bindings: std::collections::HashMap::new(),
        }
    }

    /// Where a formula of the node at `node_path` is worked out: in its own document when a mount
    /// brought it in - see `Boundary` - and otherwise where it is.
    fn in_its_own_document(
        document_root: &'a [OverseerNode],
        node_path: Vec<String>,
    ) -> (&'a [OverseerNode], Vec<String>) {
        match FormulaEvaluator::in_its_own_document(&node_path, document_root) {
            Some((frame, own)) => (frame, own),
            None => (document_root, node_path),
        }
    }

    /// Clone with added variable binding
    pub fn with_var(&self, name: &str, value: BoundValue<'a>) -> Self {
        let mut vars = self.var_bindings.clone();
        vars.insert(name.to_string(), value);
        Self {
            current_node: self.current_node,
            parent_node: self.parent_node,
            document_root: self.document_root,
            node_path: self.node_path.clone(),
            var_bindings: vars,
        }
    }
}

impl FormulaEvaluator {
    /// What `depth()` gives: how deep the entry the formula is in stands in the tree of the
    /// nearest list above it drawn with `tree=`.
    ///
    /// A tree whose entries hold their children in a list named by `tree=` has the depth in the
    /// path itself - each further `<tree>/<entry>` pair is one level down. A tree by a field
    /// naming the parent's key counts the steps up that chain within the list. A chain that
    /// meets a parent not in the list ends there; one that meets a cycle ends at it, so every entry
    /// of a cycle is 0 - the page draws only the first of one at the top, by an order a reader's
    /// sort can change, which a formula cannot know.
    fn depth_in_tree(context: &EvaluationContext) -> Result<OverseerValue, OverseerError> {
        let path = &context.node_path;
        let mut found = None;
        for i in (1..path.len()).rev() {
            let Some(list) = Self::resolve_path_to_node(&path[..i], context.document_root) else {
                continue;
            };
            if list.node_type != "list" {
                continue;
            }
            if let Some(OverseerValue::String(tree)) = list.parameters.get("tree") {
                if !tree.trim().is_empty() {
                    found = Some((i, list, tree.trim().to_string()));
                    break;
                }
            }
        }
        let Some((at, list, tree)) = found else {
            return Err(OverseerError::FormulaError(
                "depth() is only for a formula inside an entry of a list drawn as a tree"
                    .to_string(),
            ));
        };
        let entry = crate::addressing::step_among(&list.children, &path[at]).ok_or_else(|| {
            OverseerError::FormulaError("depth(): the entry is not in its list".to_string())
        })?;

        let holds_its_children = crate::addressing::effective_children(entry)
            .into_iter()
            .any(|(_, child)| child.name == tree && child.node_type == "list");
        if holds_its_children {
            let mut depth = 0;
            let mut step = at + 1;
            while step + 1 < path.len() && path[step] == tree {
                depth += 1;
                step += 2;
            }
            return Ok(OverseerValue::Integer(depth));
        }

        // The chain runs through the other entries' keys and parents, so a change to any of
        // them can move this one: both are read for every entry, and which entries there are.
        let key = match list.parameters.get("key") {
            Some(OverseerValue::String(k)) if !k.is_empty() => k.clone(),
            _ => {
                return Err(OverseerError::FormulaError(
                    "depth(): a tree by a parent field needs its list's key=".to_string(),
                ))
            }
        };
        let list_path = &path[..at];
        crate::dependencies::note_read_of_entries(list_path);
        crate::dependencies::note_read_of_every_entry(list_path, std::slice::from_ref(&tree));
        crate::dependencies::note_read_of_every_entry(list_path, std::slice::from_ref(&key));

        let mut by_key: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for (place, child) in list.children.iter().enumerate() {
            if let Some(k) = crate::addressing::key_of(child, &key) {
                by_key.entry(k).or_insert(place);
            }
        }
        let parent_of = |place: usize| -> Option<usize> {
            let said = crate::addressing::key_of(&list.children[place], &tree)?;
            by_key.get(&said).copied().filter(|p| *p != place)
        };
        let Some(start) = list.children.iter().position(|c| std::ptr::eq(c, entry)) else {
            return Ok(OverseerValue::Integer(0));
        };
        let mut seen = vec![start];
        let mut here = start;
        while let Some(up) = parent_of(here) {
            if let Some(cycle_from) = seen.iter().position(|s| *s == up) {
                return Ok(OverseerValue::Integer(cycle_from as i64));
            }
            seen.push(up);
            here = up;
        }
        Ok(OverseerValue::Integer(seen.len() as i64 - 1))
    }

    /// Helper: resolve a path like [root, child, grandchild] to a node reference in document_root
    fn resolve_path_to_node<'a>(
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
                trail.push(child.name.clone());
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

    fn find_value_by_name_deep(node: &OverseerNode, name: &str) -> Option<OverseerValue> {
        Self::find_value_by_name_deep_from(node, name, &mut Vec::new())
    }

    /// The same search, keeping the trail of names walked to get there.
    ///
    /// A bare name can name something nested several levels down - `due_minutes` sits beside a
    /// div and reads `due_hour` inside it - and a read that cannot say where it landed cannot be
    /// recorded. `under` is where the search started, and is prepended by the caller that knows
    /// it; what is built here is the part below that.
    fn find_value_by_name_deep_from(
        node: &OverseerNode,
        name: &str,
        trail: &mut Vec<String>,
    ) -> Option<OverseerValue> {
        for child in &node.children {
            // Not into a context: a search going down meets the contexts of containers the
            // reader is not in, and a context is found by climbing - see `contexts`.
            if crate::contexts::is_context(child) {
                continue;
            }
            // A wrapper adds no step to the trail, as it adds none to a path.
            let wrapper = crate::addressing::is_wrapper(child);
            if !wrapper {
                trail.push(child.name.clone());
            }
            if !wrapper && child.name == name {
                // Prefer computed/effective value if present
                if let Some(v) = Self::get_effective_param(&child.parameters, "value") {
                    return Some(v.clone());
                }
                // If value is Null and a fallback exists, try literal fallback here (formulas evaluated elsewhere)
                if let Some(fb) = child.parameters.get("_computed_fallback") {
                    return Some(fb.clone());
                }
            }
            if let Some(v) = Self::find_value_by_name_deep_from(child, name, trail) {
                return Some(v);
            }
            if !wrapper {
                trail.pop();
            }
        }
        None
    }

    /// The first node anywhere in the document with this name. A context counts only at the top,
    /// where it is the document's own and every reader is inside it.
    fn find_node_by_name<'a>(roots: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
        if let Some(copy) = Self::top_level(roots)
            .find(|n| crate::contexts::is_copy(n) && n.name == name)
        {
            return Some(copy);
        }
        Self::find_outside_contexts(roots, name)
    }

    fn find_outside_contexts<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
        for n in nodes {
            if crate::contexts::is_context(n) {
                continue;
            }
            if n.name == name {
                return Some(n);
            }
            if let Some(found) = Self::find_outside_contexts(&n.children, name) {
                return Some(found);
            }
        }
        None
    }

    fn find_node_by_name_deep<'a>(node: &'a OverseerNode, name: &str) -> Option<&'a OverseerNode> {
        for child in &node.children {
            if crate::contexts::is_context(child) {
                continue;
            }
            if child.name == name {
                return Some(child);
            }
            if let Some(found) = Self::find_node_by_name_deep(child, name) {
                return Some(found);
            }
        }
        None
    }
}

// Parser combinators for formula expressions

/// Parse a complete expression with operator precedence
fn expression(input: &str) -> IResult<&str, FormulaExpression> {
    // Highest level: ternary operator
    ternary_expression(input)
}

/// Ternary operator: condition ? then : else
fn ternary_expression(input: &str) -> IResult<&str, FormulaExpression> {
    // Helper to skip ASCII whitespaces (consistent with multispace0 for our inputs)
    fn skip_ws(s: &str) -> &str {
        let mut i = 0usize;
        for ch in s.chars() {
            if ch.is_whitespace() {
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        &s[i..]
    }

    let (rest, cond) = logical_or_expression(input)?;
    // Try to parse '?' following the condition
    let r1 = skip_ws(rest);
    if r1.starts_with('?') {
        let mut after_q = &r1[1..];
        after_q = skip_ws(after_q);
        if after_q.starts_with(':') {
            // Elvis form: A ?: C  => then = A, else = C
            let mut after_colon = &after_q[1..];
            after_colon = skip_ws(after_colon);
            let (rest_after, else_e) = ternary_expression(after_colon)?;
            return Ok((
                rest_after,
                FormulaExpression::Conditional {
                    condition: Box::new(cond.clone()),
                    then_branch: Box::new(cond),
                    else_branch: Box::new(else_e),
                },
            ));
        } else {
            // Standard ternary: parse then and else branches
            let (after_then, then_e) = ternary_expression(after_q)?;
            let r2 = skip_ws(after_then);
            if !r2.starts_with(':') {
                return Err(nom::Err::Error(nom::error::Error {
                    input: r2,
                    code: nom::error::ErrorKind::Char,
                }));
            }
            let mut after_colon = &r2[1..];
            after_colon = skip_ws(after_colon);
            let (rest_after, else_e) = ternary_expression(after_colon)?;
            return Ok((
                rest_after,
                FormulaExpression::Conditional {
                    condition: Box::new(cond),
                    then_branch: Box::new(then_e),
                    else_branch: Box::new(else_e),
                },
            ));
        }
    }
    Ok((rest, cond))
}

/// Logical OR (||) with short-circuit semantics at evaluation time
fn logical_or_expression(input: &str) -> IResult<&str, FormulaExpression> {
    let (input, first) = logical_and_expression(input)?;
    let (input, ops) = many0(pair(
        delimited(multispace0, tag("||"), multispace0),
        logical_and_expression,
    ))(input)?;
    Ok((
        input,
        ops.into_iter()
            .fold(first, |acc, (_, expr)| FormulaExpression::BinaryOp {
                left: Box::new(acc),
                operator: BinaryOperator::Or,
                right: Box::new(expr),
            }),
    ))
}

/// Logical AND (&&)
fn logical_and_expression(input: &str) -> IResult<&str, FormulaExpression> {
    let (input, first) = comparison_expression(input)?;
    let (input, ops) = many0(pair(
        delimited(multispace0, tag("&&"), multispace0),
        comparison_expression,
    ))(input)?;
    Ok((
        input,
        ops.into_iter()
            .fold(first, |acc, (_, expr)| FormulaExpression::BinaryOp {
                left: Box::new(acc),
                operator: BinaryOperator::And,
                right: Box::new(expr),
            }),
    ))
}

/// New: comparison layer (==, !=, <, <=, >, >=) with lower precedence than +,-
fn comparison_expression(input: &str) -> IResult<&str, FormulaExpression> {
    let (input, first) = additive_expression(input)?;
    let (input, ops) = many0(pair(
        delimited(
            multispace0,
            alt((
                tag("=="),
                tag("!="),
                tag("<="),
                tag(">="),
                tag("<"),
                tag(">"),
            )),
            multispace0,
        ),
        additive_expression,
    ))(input)?;

    Ok((
        input,
        ops.into_iter().fold(first, |acc, (op, expr)| {
            let operator = match op {
                "==" => BinaryOperator::Equal,
                "!=" => BinaryOperator::NotEqual,
                "<" => BinaryOperator::LessThan,
                "<=" => BinaryOperator::LessThanOrEqual,
                ">" => BinaryOperator::GreaterThan,
                ">=" => BinaryOperator::GreaterThanOrEqual,
                _ => unreachable!(),
            };
            FormulaExpression::BinaryOp {
                left: Box::new(acc),
                operator,
                right: Box::new(expr),
            }
        }),
    ))
}

/// Parse addition and subtraction (lowest precedence)
fn additive_expression(input: &str) -> IResult<&str, FormulaExpression> {
    let (input, first) = multiplicative_expression(input)?;
    let (input, operations) = many0(pair(
        delimited(multispace0, alt((char('+'), char('-'))), multispace0),
        multiplicative_expression,
    ))(input)?;

    Ok((
        input,
        operations.into_iter().fold(first, |acc, (op, expr)| {
            let operator = match op {
                '+' => BinaryOperator::Add,
                '-' => BinaryOperator::Subtract,
                _ => unreachable!(),
            };
            FormulaExpression::BinaryOp {
                left: Box::new(acc),
                operator,
                right: Box::new(expr),
            }
        }),
    ))
}

/// Parse multiplication and division (higher precedence)
fn multiplicative_expression(input: &str) -> IResult<&str, FormulaExpression> {
    let (input, first) = unary_expression(input)?;
    let (input, operations) = many0(pair(
        delimited(multispace0, alt((char('*'), char('/'), char('%'))), multispace0),
        unary_expression,
    ))(input)?;

    Ok((
        input,
        operations.into_iter().fold(first, |acc, (op, expr)| {
            let operator = match op {
                '*' => BinaryOperator::Multiply,
                '/' => BinaryOperator::Divide,
                '%' => BinaryOperator::Modulo,
                _ => unreachable!(),
            };
            FormulaExpression::BinaryOp {
                left: Box::new(acc),
                operator,
                right: Box::new(expr),
            }
        }),
    ))
}

/// A `-` before a value negates it, unless the value is a number literal, which carries its
/// own sign.
fn negation(input: &str) -> IResult<&str, UnaryOperator> {
    let (rest, _) = delimited(multispace0, char('-'), multispace0)(input)?;
    let (after_space, _) = multispace0(input)?;
    if number(after_space).is_ok() {
        return Err(nom::Err::Error(nom::error::Error::new(input, nom::error::ErrorKind::Not)));
    }
    Ok((rest, UnaryOperator::Negate))
}

/// Parse unary expressions like !expr and -expr
fn unary_expression(input: &str) -> IResult<&str, FormulaExpression> {
    let (input, prefixes) = many0(alt((
        map(delimited(multispace0, char('!'), multispace0), |_| UnaryOperator::Not),
        negation,
    )))(input)?;
    let (input, mut expr) = primary_expression(input)?;
    // Parse zero or more method calls for chaining
    let (input, calls) = many0(method_call)(input)?;
    if !calls.is_empty() {
        expr = FormulaExpression::MethodChain {
            base: Box::new(expr),
            calls,
        };
    }
    // Optionally parse a parameter suffix like .color AFTER method calls
    let (input, param_opt) = opt(preceded(
        char('.'),
        take_while1(|c: char| c.is_alphanumeric() || c == '_' || c == '-'),
    ))(input)?;
    if let Some(param) = param_opt {
        let param = param.to_string();
        expr = match expr {
            FormulaExpression::FieldReference(name) => FormulaExpression::PathParam {
                path: vec![name],
                param,
            },
            FormulaExpression::PathReference(path) => FormulaExpression::PathParam { path, param },
            other => other,
        };
    }
    // Parse zero or more path tail segments like /child/grand after a method chain or any expr
    let (mut input, tail_segments) = many0(preceded(
        char('/'),
        path_segment,
    ))(input)?;
    let mut followed = !tail_segments.is_empty();
    if followed {
        expr = FormulaExpression::PathFollow {
            base: Box::new(expr),
            segments: tail_segments.into_iter().map(|s| s.to_string()).collect(),
        };
    }
    // What a tail names can be read on, as any list can - `Days.at(day)/meals.count()` - and a
    // further tail after that, left to right.
    while followed {
        let (rest, calls) = many0(method_call)(input)?;
        if calls.is_empty() {
            break;
        }
        expr = FormulaExpression::MethodChain { base: Box::new(expr), calls };
        let (rest, tail_segments) = many0(preceded(
            char('/'),
            path_segment,
        ))(rest)?;
        input = rest;
        followed = !tail_segments.is_empty();
        if followed {
            expr = FormulaExpression::PathFollow {
                base: Box::new(expr),
                segments: tail_segments.into_iter().map(|s| s.to_string()).collect(),
            };
        }
    }
    // The one written last sits next to the value, so it is applied first.
    for operator in prefixes.into_iter().rev() {
        expr = FormulaExpression::UnaryOp {
            operator,
            expr: Box::new(expr),
        };
    }
    Ok((input, expr))
}

/// Parse primary expressions (numbers, identifiers, function calls, parentheses)
fn primary_expression(input: &str) -> IResult<&str, FormulaExpression> {
    // Parse an atom first
    let (input, atom) = delimited(
        multispace0,
        alt((
            lambda_literal,
            parenthesized_expression,
            function_call,
            string_literal,
            bool_literal,
            current_path_reference,
            relative_path_reference,
            own_path_reference,
            path_reference,
            number,
            field_reference,
        )),
        multispace0,
    )(input)?;
    Ok((input, atom))
}

/// Parse lambda literals: |x| expr or |acc, x| expr
fn lambda_literal(input: &str) -> IResult<&str, FormulaExpression> {
    use nom::multi::separated_list1;
    let (input, _) = char('|')(input)?;
    let (input, params) = separated_list1(
        delimited(multispace0, char(','), multispace0),
        map(
            take_while1(|c: char| c.is_alphanumeric() || c == '_'),
            |s: &str| s.to_string(),
        ),
    )(input)?;
    let (input, _) = char('|')(input)?;
    let (input, body) = expression(input)?;
    Ok((
        input,
        FormulaExpression::Lambda {
            params,
            body: Box::new(body),
        },
    ))
}

/// Parse a method call: .name(args?)
fn method_call(input: &str) -> IResult<&str, MethodCall> {
    use nom::multi::separated_list0;
    let (input, _) = delimited(multispace0, char('.'), multispace0)(input)?;
    let (input, name) = take_while1(|c: char| c.is_alphabetic() || c == '_')(input)?;
    // parse arguments within parentheses (optional content)
    let (input, args_opt) = delimited(
        delimited(multispace0, char('('), multispace0),
        opt(separated_list0(
            delimited(multispace0, char(','), multispace0),
            expression,
        )),
        delimited(multispace0, char(')'), multispace0),
    )(input)?;
    let args = args_opt.unwrap_or_else(|| vec![]);
    Ok((
        input,
        MethodCall {
            name: name.to_string(),
            args,
        },
    ))
}

/// Where the formula whose text follows `$(` ends: the index of the `)` that closes it, or None
/// when nothing does. A bracket inside a quoted string is part of the string, and a string runs
/// from `"` to the next `"` with no escapes, as `string_literal` reads it - so what the parser
/// takes for a formula is what the evaluator reads, and `$("a)" + "b")` is one formula.
pub(crate) fn formula_end(after_open: &str) -> Option<usize> {
    let mut depth = 1;
    let mut in_string = false;
    for (i, c) in after_open.char_indices() {
        match c {
            '"' => in_string = !in_string,
            '(' if !in_string => depth += 1,
            ')' if !in_string => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parse string literals: quoted strings or #HEX-like values used for colors
fn string_literal(input: &str) -> IResult<&str, FormulaExpression> {
    // Quoted string
    let quoted = map(
        delimited(char('"'), take_while(|c| c != '"'), char('"')),
        |s: &str| FormulaExpression::StringLiteral(s.to_string()),
    );
    // #hex literal (letters/numbers)
    let hexish = map(
        preceded(char('#'), take_while1(|c: char| c.is_ascii_hexdigit())),
        |s: &str| FormulaExpression::StringLiteral(format!("#{s}")),
    );
    alt((quoted, hexish))(input)
}

/// Parse boolean literals true/false ensuring word boundary (not followed by ident char)
fn bool_literal(input: &str) -> IResult<&str, FormulaExpression> {
    // Match 'true' or 'false'
    let (rest, word) = alt((tag("true"), tag("false")))(input)?;
    // Ensure next char is not an identifier character (avoid consuming prefix of a longer identifier)
    let (_rest2, next) = opt(peek(take_while1(|c: char| c.is_alphanumeric() || c == '_')))(rest)?;
    if next.is_some() {
        // Fail this alternative so other parsers (e.g., field_reference) can match
        return Err(nom::Err::Error(nom::error::Error::new(
            rest,
            nom::error::ErrorKind::Alpha,
        )));
    }
    Ok((rest, FormulaExpression::BooleanLiteral(word == "true")))
}

/// Parse parenthesized expressions
fn parenthesized_expression(input: &str) -> IResult<&str, FormulaExpression> {
    delimited(char('('), expression, char(')'))(input)
}

/// Parse numbers (integers and floats), written as a document's values write them. `inf` and
/// `nan` are numbers only as whole words: `info` is a field.
fn number(input: &str) -> IResult<&str, FormulaExpression> {
    let unsigned = input.strip_prefix('+').unwrap_or(input);
    let (len, _) = crate::numbers::number_at_start(unsigned)
        .ok_or_else(|| nom::Err::Error(nom::error::Error::new(input, nom::error::ErrorKind::Float)))?;
    let (literal, rest) = unsigned.split_at(len);
    match crate::numbers::float_of(literal) {
        Some(n) => Ok((rest, FormulaExpression::Number(n))),
        None => Err(nom::Err::Error(nom::error::Error::new(input, nom::error::ErrorKind::Float))),
    }
}

/// Parse field references (simple identifiers)
fn field_reference(input: &str) -> IResult<&str, FormulaExpression> {
    map(
        take_while1(|c: char| c.is_alphanumeric() || c == '_'),
        |s: &str| FormulaExpression::FieldReference(s.to_string()),
    )(input)
}

/// One step of a path: a name, and which of that name it means when siblings share it -
/// `note#1` is the second `note`, as in an address.
fn path_segment(input: &str) -> IResult<&str, &str> {
    nom::combinator::recognize(pair(
        take_while1(|c: char| c.is_alphanumeric() || c == '_' || c == '-'),
        opt(pair(char('#'), nom::character::complete::digit1)),
    ))(input)
}

/// Parse path references like ../field or ../../field
fn path_reference(input: &str) -> IResult<&str, FormulaExpression> {
    map(
        pair(
            tag(".."),
            many0(preceded(
                char('/'),
                alt((
                    tag(".."),
                    path_segment,
                )),
            )),
        ),
        |(_, parts): (&str, Vec<&str>)| {
            let mut path = vec!["..".to_string()];
            path.extend(parts.into_iter().map(|s| s.to_string()));
            FormulaExpression::PathReference(path)
        },
    )(input)
}

/// Parse paths from the node the formula belongs to, like ./field or ./group/field.
///
/// The node's own, and nothing further up. A bare `field` finds the same thing when it is there,
/// but goes on looking through every ancestor when it is not, and `../field` starts a level too
/// high to say it - so an action on a pressable entry, which runs from the entry itself, had no
/// way to name the entry's own field and be sure of getting nothing else.
fn own_path_reference(input: &str) -> IResult<&str, FormulaExpression> {
    use nom::multi::separated_list1;
    let (input, _) = tag("./")(input)?;
    let (input, segments) = separated_list1(
        char('/'),
        path_segment,
    )(input)?;
    let mut path = vec![".".to_string()];
    path.extend(segments.iter().map(|s| s.to_string()));
    Ok((input, FormulaExpression::PathReference(path)))
}

/// Parse current-node anchored paths like /child or /child/grandchild
fn current_path_reference(input: &str) -> IResult<&str, FormulaExpression> {
    use nom::multi::separated_list1;
    let (input, _) = char('/')(input)?;
    let (input, segments) = separated_list1(
        char('/'),
        path_segment,
    )(input)?;
    if segments.is_empty() {
        return Err(nom::Err::Error(nom::error::Error::new(
            input,
            nom::error::ErrorKind::SeparatedList,
        )));
    }
    let mut path = vec!["/".to_string()];
    path.extend(segments.iter().map(|s| s.to_string()));
    Ok((input, FormulaExpression::PathReference(path)))
}

/// Parse identifier-based relative paths like GrandChild/Inner/x (no whitespace around '/')
fn relative_path_reference(input: &str) -> IResult<&str, FormulaExpression> {
    use nom::multi::separated_list1;
    let (input, segments) = separated_list1(
        char('/'),
        path_segment,
    )(input)?;
    // Ensure first segment starts with alpha or underscore to avoid consuming numbers
    if segments.is_empty()
        || !segments[0].chars().next().unwrap_or('0').is_alphabetic()
            && segments[0].chars().next().unwrap_or('_') != '_'
    {
        return Err(nom::Err::Error(nom::error::Error::new(
            input,
            nom::error::ErrorKind::Alpha,
        )));
    }
    // Require at least two segments (must contain a slash)
    if segments.len() < 2 {
        return Err(nom::Err::Error(nom::error::Error::new(
            input,
            nom::error::ErrorKind::SeparatedList,
        )));
    }
    Ok((
        input,
        FormulaExpression::PathReference(segments.iter().map(|s| s.to_string()).collect()),
    ))
}

// ================= Method chain evaluation helpers =================

/// A chain over a list that summaries of the parts the list has not read can answer - see
/// `FormulaEvaluator::summarised`.
struct Summarised {
    /// What a filter compares with its reader: the entry's side, as a lambda over the entry -
    /// `|x| x/parent`, `|x| day(x/finished_at)` - the reader's side, whether the entry's side
    /// is on the left, and whether the entry's side holds several values of which one is to be
    /// the reader's - `x/labels.filter(|t| t == ../tag).count() > 0` - rather than being it.
    keyed: Option<(FormulaExpression, FormulaExpression, bool, bool)>,
    /// The filters and maps each entry goes through, that comparison taken out.
    steps: Vec<MethodCall>,
    /// What the last step reads of each item, as `sum(|x| x/points)` does.
    projection: Option<FormulaExpression>,
    /// The fields of an entry the chain reads.
    fields: Vec<String>,
    /// The chain, as its summaries are kept under.
    name: String,
}

#[derive(Debug, Clone)]
pub(crate) enum ListItem<'a> {
    Node(&'a OverseerNode),
    Value(OverseerValue),
}

/// Where each entry of a list sits, by the string one of its fields holds.
///
/// Built once for a list and a field, then used by every `x/field == "..."` filter on it for the
/// rest of the pass. Strings only: `compare_values` calls two strings equal exactly when they
/// match byte for byte, so grouping by the string groups precisely what equality would. Across
/// types it would not - `5` equals `"5"`, yet `5.0` does not equal `"5.0"` - and an index cannot
/// stand in for a comparison that is not transitive.
type EqualityIndex = std::collections::HashMap<String, Vec<usize>>;

/// What an equality index groups a list's entries by: a field they hold, or a function of their
/// own fields, as a lambda over the entry - `|x| day(x/finished_at)`.
enum IndexedBy {
    Field(String),
    Function(FormulaExpression),
}

impl IndexedBy {
    /// The name the index is kept under for its list during a pass.
    fn name(&self) -> String {
        match self {
            IndexedBy::Field(field) => field.clone(),
            IndexedBy::Function(function) => format!("{:?}", function),
        }
    }
}

impl FormulaEvaluator {
    /// What a node offers to a method chain.
    ///
    /// Ordinarily its children - `intake.map(...)` walks the entries of a list. A `tags` node
    /// has no children: it holds `"lidl,edeka,ikea"`, and what it means is those three values.
    /// Handing them over here is what lets every method that already exists work on a set of
    /// tags, rather than each of them needing to learn what a tag is.
    fn items_of(node: &OverseerNode) -> Vec<ListItem<'_>> {
        if node.node_type == "tags" {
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
    fn evaluate_method_chain<'c>(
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
                && node.node_type != "tags"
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
                            .unwrap_or_else(|| OverseerValue::Null));
                    }
                    came_from = None;
                    continue;
                }
            }
            match call.name.as_str() {
                "map" => {
                    let lambda = call.args.get(0).ok_or_else(|| {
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
                    let key_val_expr = call.args.get(0).ok_or_else(|| {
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
                    // Scan list for the first item whose child named key_field has value == target_key_value
                    let mut found: Option<ListItem> = None;
                    for item in list.into_iter() {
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
                    let lambda = call.args.get(0).ok_or_else(|| {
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
                                            *n,
                                            base_node,
                                            {
                                                // Best-effort path: start from current path, append base and item names
                                                let mut p = context.node_path.clone();
                                                // Append base name if resolvable
                                                if let Some(bn) = base_node
                                                {
                                                    p.push(bn.name.clone());
                                                }
                                                p.push(n.name.clone());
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
                    let res = best.unwrap_or_else(|| OverseerValue::Null);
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
                    let res = best.unwrap_or_else(|| OverseerValue::Null);
                    debug_evaluator!("[EVAL] min => {:?}", res);
                    return Ok(res);
                }
                "avg" | "average" => {
                    // Support optional projection arg: avg(expr)
                    if let Some(proj) = call.args.get(0) {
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
                                            *n,
                                            base_node,
                                            {
                                                let mut p = context.node_path.clone();
                                                if let Some(bn) = base_node
                                                {
                                                    p.push(bn.name.clone());
                                                }
                                                p.push(n.name.clone());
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
                    let default = if let Some(arg0) = call.args.get(0) {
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
                    let out = default.unwrap_or_else(|| OverseerValue::Null);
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

    fn item_to_number(item: &ListItem) -> Option<f64> {
        match item {
            ListItem::Value(v) => Self::value_to_number(v).ok(),
            ListItem::Node(n) => {
                if let Some(v) = Self::value_of_node(n) {
                    Self::value_to_number(&v).ok()
                } else {
                    None
                }
            }
        }
    }

    /// Extract a value suitable for generic comparison from a list item.
    /// - For Value items, use as-is.
    /// - For Node items, use the effective "value" parameter if present; otherwise None.
    fn item_to_value(item: &ListItem) -> Option<OverseerValue> {
        match item {
            ListItem::Value(v) => Some(v.clone()),
            ListItem::Node(n) => {
                if let Some(v) = Self::value_of_node(n) {
                    Some(v)
                } else {
                    None
                }
            }
        }
    }

    fn normalize_number(n: f64) -> OverseerValue {
        if n.fract() == 0.0 && n >= i64::MIN as f64 && n <= i64::MAX as f64 {
            OverseerValue::Integer(n as i64)
        } else {
            OverseerValue::Float(n)
        }
    }

    /// The one node an expression names, when it names exactly one.
    ///
    /// Kept as it was for every caller that only wants a node or nothing. What it cannot say is
    /// *why* there is nothing, and one caller needs to know - see `eval_expr_to_nodes`.
    fn eval_expr_to_node<'a>(
        expr: &FormulaExpression,
        context: &'a EvaluationContext,
    ) -> Option<&'a OverseerNode> {
        match Self::eval_expr_to_nodes(expr, context, false) {
            Some(found) if found.len() == 1 => Some(found[0]),
            _ => None,
        }
    }

    /// The one cell `Board.at(x, y)` names, with its read recorded - `None` when the chain is
    /// anything else, and `Some(None)` when it names nothing.
    ///
    /// What is read is which cells the grid holds, `Board#_entries`, and the cell itself: a toggle
    /// of one cell reaches what read that cell, and a grid made over again reaches all of them.
    /// When the caller reads on below the cell - `Board.at(x, y)/alive` - it records the field it
    /// lands on, and the cell is left out. A read of the whole cell would be reached by a change
    /// to any of its fields, and a neighbour count is one of them: on a game of life's board each
    /// count reached its neighbours' and so every count on the board, as the whole grid did.
    ///
    /// Only where the pass knows where the cell really is. Elsewhere the caller cannot say which
    /// path it read below the cell, and the grid is read whole, as it always was.
    fn one_cell_of_a_grid<'a>(
        base: &FormulaExpression,
        calls: &[MethodCall],
        context: &'a EvaluationContext,
        followed: bool,
    ) -> Option<Option<&'a OverseerNode>> {
        if calls.len() != 1 || calls[0].name != "at" {
            return None;
        }
        if !matches!(
            base,
            FormulaExpression::PathReference(_) | FormulaExpression::FieldReference(_)
        ) {
            return None;
        }
        let (walked, grid) = Self::named_node(base, context)?;
        let cell = match Self::grid_pick(grid, &calls[0], context)? {
            Ok(cells) if cells.len() == 1 => cells[0],
            Ok(_) => return None,
            Err(_) => {
                crate::dependencies::note_read(&walked);
                return Some(None);
            }
        };
        match (Self::path_in_pass(grid), Self::path_in_pass(cell)) {
            (Some((_, grid_path)), Some((_, cell_path))) => {
                crate::dependencies::note_read_of_entries(&grid_path);
                if !followed {
                    crate::dependencies::note_read(&cell_path);
                }
            }
            _ => crate::dependencies::note_read(&walked),
        }
        Some(Some(cell))
    }

    /// What a calendar's own methods pick out of its cells: `cells()` the days in view, in date
    /// order, and `at(date)` the one cell of a day, in view or not. A day nobody wrote and not in
    /// view has no cell of its own, and reads as what its template has - the template itself, at
    /// its place in the document; a calendar of a field type gives no cell, and `at()` reads as the
    /// type's empty value - see `calendar_day_left_empty`.
    fn calendar_pick<'a>(
        calendar: &'a OverseerNode,
        call: &MethodCall,
        context: &EvaluationContext<'a>,
    ) -> Option<Result<Vec<&'a OverseerNode>, OverseerError>> {
        Self::calendar_pick_in(calendar, call, context, context.document_root)
    }

    /// `calendar_pick`, for a calendar of the document `root`. A mounted calendar's template and
    /// a mounted view's `of=` are named in the calendar's own file, and looked for there.
    fn calendar_pick_in<'a>(
        calendar: &'a OverseerNode,
        call: &MethodCall,
        context: &EvaluationContext<'a>,
        root: &'a [OverseerNode],
    ) -> Option<Result<Vec<&'a OverseerNode>, OverseerError>> {
        let root = Self::document_of(calendar, root);
        // A view reads the days of the calendar it shows: `cells()` those in its own range,
        // `at()` any of them - see `resolver::make_calendar_view`.
        if let Some(OverseerValue::String(of)) = calendar.parameters.get(crate::resolver::VIEW_OF) {
            let target = crate::addressing::find(root, of)?;
            if call.name == "cells" && call.args.is_empty() {
                let mark = match calendar.parameters.get(crate::resolver::VIEW_AT) {
                    Some(OverseerValue::String(at)) => format!("{}{}", crate::resolver::IN_VIEW_OF, at),
                    _ => return Some(Ok(Vec::new())),
                };
                return Some(Ok(target
                    .children
                    .iter()
                    .filter(|cell| matches!(cell.parameters.get(&mark), Some(OverseerValue::Boolean(true))))
                    .collect()));
            }
            return Self::calendar_pick_in(target, call, context, root);
        }
        let in_view = |cell: &&OverseerNode| {
            matches!(cell.parameters.get(crate::resolver::IN_VIEW), Some(OverseerValue::Boolean(true)))
        };
        match call.name.as_str() {
            "cells" => {
                if !call.args.is_empty() {
                    return Some(Err(OverseerError::FormulaError("cells() takes no arguments".to_string())));
                }
                Some(Ok(calendar.children.iter().filter(in_view).collect()))
            }
            "at" => {
                if call.args.len() != 1 {
                    return Some(Err(OverseerError::FormulaError("a calendar's at() takes 1 argument, a date".to_string())));
                }
                let day = match Self::evaluate_expression(&call.args[0], context) {
                    Ok(value) => match Self::to_local_date(&value) {
                        Some(day) => day,
                        None => {
                            return Some(Err(OverseerError::FormulaError(format!(
                                "a calendar's at() wants a date, not {:?}",
                                value
                            ))))
                        }
                    },
                    Err(e) => return Some(Err(e)),
                };
                let name = crate::addressing::date_name(day);
                if let Some(cell) = calendar.children.iter().find(|c| c.name == name) {
                    // A written day out of every range is kept as written until reached - see
                    // `resolver::make_calendar_cells`.
                    crate::resolver::note_reached(cell);
                    return Some(Ok(vec![cell]));
                }
                let template = match calendar.parameters.get("entry") {
                    Some(OverseerValue::Template(path)) => crate::bases::in_document(root, path),
                    _ => None,
                };
                Some(Ok(template.into_iter().collect()))
            }
            _ => None,
        }
    }

    /// What `Days.at(date)` reads as for a day with no cell, in a calendar of a field type: the
    /// type's empty value, which is what the cell would hold. `None` for anything else.
    fn calendar_day_left_empty(
        calendar: Option<&OverseerNode>,
        call: &MethodCall,
        root: &[OverseerNode],
    ) -> Option<OverseerValue> {
        let calendar = calendar.filter(|c| c.node_type == "calendar" && call.name == "at")?;
        // A view's days are the calendar's it shows.
        let calendar = match calendar.parameters.get(crate::resolver::VIEW_OF) {
            Some(OverseerValue::String(of)) => crate::addressing::find(Self::document_of(calendar, root), of)?,
            _ => calendar,
        };
        match calendar.parameters.get("entry") {
            Some(OverseerValue::String(type_name)) => Some(match type_name.as_str() {
                "int" => OverseerValue::Integer(0),
                "float" => OverseerValue::Float(0.0),
                "bool" | "checkbox" => OverseerValue::Boolean(false),
                _ => OverseerValue::String(String::new()),
            }),
            _ => None,
        }
    }

    /// What a grid's own methods pick out of its cells, row by row: `cells()` all of them,
    /// `row(n)` and `column(n)` one line, `at(column, row)` one cell, each counted from 0. `None`
    /// for any other method, or for a node that is not a grid. A place outside the grid is an
    /// error, as a field that is not there is. An array, one row, has `cells()` and `at(n)`.
    fn grid_pick<'a>(
        grid: &'a OverseerNode,
        call: &MethodCall,
        context: &EvaluationContext<'a>,
    ) -> Option<Result<Vec<&'a OverseerNode>, OverseerError>> {
        if grid.node_type == "calendar" {
            return Self::calendar_pick(grid, call, context);
        }
        let array = grid.node_type == "array";
        let methods: &[&str] = if array {
            &["cells", "at"]
        } else {
            &["cells", "row", "column", "at"]
        };
        if !(array || grid.node_type == "grid") || !methods.contains(&call.name.as_str()) {
            return None;
        }
        let (columns, rows) = crate::resolver::grid_size(grid).unwrap_or((0, 0));
        let wanted = call.args.len();
        let expected = match call.name.as_str() {
            "cells" => 0,
            "at" if !array => 2,
            _ => 1,
        };
        if wanted != expected {
            return Some(Err(OverseerError::FormulaError(format!(
                "{}() takes {} argument(s)",
                call.name, expected
            ))));
        }
        let mut places = Vec::with_capacity(expected);
        for arg in &call.args {
            let place = match Self::evaluate_expression(arg, context) {
                Ok(OverseerValue::Integer(n)) if n >= 0 => n as usize,
                Ok(OverseerValue::Float(f)) if f >= 0.0 && f.fract() == 0.0 => f as usize,
                Ok(other) => {
                    return Some(Err(OverseerError::FormulaError(format!(
                        "{}() wants a place from 0, not {:?}",
                        call.name, other
                    ))))
                }
                Err(e) => return Some(Err(e)),
            };
            places.push(place);
        }
        if array {
            places.push(0);
        }
        let outside = match call.name.as_str() {
            "row" => places[0] >= rows,
            "column" => places[0] >= columns,
            "at" => places[0] >= columns || places[1] >= rows,
            _ => false,
        };
        if outside {
            return Some(Err(OverseerError::FormulaError(if array {
                format!("array '{}' is {} long, and has no at({})", grid.name, columns, places[0])
            } else {
                format!(
                    "grid '{}' is {} by {}, and has no {}{:?}",
                    grid.name, columns, rows, call.name, places
                )
            })));
        }
        // A grid is filled row by row, so one cell is found by its place without reading the name
        // of every other - eight `at()`s in each of four hundred neighbour counts did that. A
        // grid laid out any other way is searched.
        if call.name == "at" {
            let wanted = (places[0], places[1]);
            if let Some(cell) = grid.children.get(places[1] * columns + places[0]) {
                if crate::addressing::place_in(&grid.node_type, &cell.name) == Some(wanted) {
                    return Some(Ok(vec![cell]));
                }
            }
        }
        let picked = grid
            .children
            .iter()
            .filter(|cell| {
                let Some((column, row)) = crate::addressing::place_in(&grid.node_type, &cell.name)
                else {
                    return false;
                };
                column < columns
                    && row < rows
                    && match call.name.as_str() {
                        "row" => row == places[0],
                        "column" => column == places[0],
                        "at" => column == places[0] && row == places[1],
                        _ => true,
                    }
            })
            .collect();
        Some(Ok(picked))
    }

    /// The node a path or a name stands for, and the path it was found at - empty when there is
    /// none to record. Records nothing itself: `eval_expr_to_nodes` records the read, and a
    /// method chain records it as what the chain made of the list - see `evaluate_method_chain`.
    fn named_node<'a>(
        expr: &FormulaExpression,
        context: &'a EvaluationContext,
    ) -> Option<(Vec<String>, &'a OverseerNode)> {
        match expr {
            FormulaExpression::PathReference(path) => Self::resolve_path_and_node(path, context),
            FormulaExpression::FieldReference(name) => {
                if let Some(BoundValue::Node(n, list)) = context.var_bindings.get(name) {
                    let walked = match list {
                        Some(list) => {
                            let mut walked = list.to_vec();
                            walked.push(crate::dependencies::EVERY_ENTRY.to_string());
                            walked
                        }
                        None => Vec::new(),
                    };
                    return Some((walked, *n));
                }
                // First, try child of the current node (rare but valid)
                if let Some(child) = context
                    .current_node
                    .get_accessible_children()
                    .into_iter()
                    .find(|c| &c.name == name)
                {
                    let mut walked = context.node_path.clone();
                    walked.push(child.name.clone());
                    return Some((walked, child));
                }
                // Next, try immediate parent for siblings
                if let Some(parent) = context.parent_node {
                    if let Some(sib) = parent
                        .get_accessible_children()
                        .into_iter()
                        .find(|c| &c.name == name)
                    {
                        let mut walked = Vec::new();
                        if context.node_path.len() >= 1 {
                            walked = context.node_path[..context.node_path.len() - 1].to_vec();
                            walked.push(sib.name.clone());
                        }
                        return Some((walked, sib));
                    }
                }
                // Then, walk ancestors using node_path in the document snapshot and search each ancestor's children
                if !context.node_path.is_empty() {
                    // Start from the parent of current and go up to root
                    let mut end = context.node_path.len();
                    while end > 0 {
                        let parent_end = end - 1;
                        if parent_end == 0 {
                            // At top-level: search among document root nodes (siblings of current)
                            if let Some(found) =
                                FormulaEvaluator::top_level(context.document_root).find(|n| &n.name == name)
                            {
                                return Some((vec![found.name.clone()], found));
                            }
                            break;
                        }
                        if let Some(parent) = FormulaEvaluator::resolve_path_to_node(
                            &context.node_path[..parent_end],
                            context.document_root,
                        ) {
                            if let Some(sib) = parent
                                .get_accessible_children()
                                .into_iter()
                                .find(|c| &c.name == name)
                            {
                                // Where it was found, not where the search began - a list named
                                // from three levels down is still that list.
                                let mut walked = context.node_path[..parent_end].to_vec();
                                walked.push(sib.name.clone());
                                return Some((walked, sib));
                            }
                        }
                        end -= 1;
                    }
                }
                None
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
                    cur = cur.get_accessible_children().into_iter().find_step(seg)?;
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
    fn eval_expr_to_nodes<'a>(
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
                // Start from base's accessible children
                let mut nodes: Vec<&OverseerNode> = base_node.get_accessible_children();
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
                            let key_val_expr = call.args.get(0)?;
                            let target = Self::evaluate_expression(key_val_expr, context).ok()?;
                            // Determine key field name from the base container (or most recent container)
                            let key_field = if let Some(OverseerValue::String(k)) =
                                current_container.parameters.get("key")
                            {
                                k
                            } else {
                                return None;
                            };
                            // Find first child whose key_field child value == target
                            let mut found: Option<&OverseerNode> = None;
                            for n in nodes.into_iter() {
                                if let Some(ch) = Self::key_of(n, &key_field)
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
                            let lambda = call.args.get(0)?;
                            // Narrowed by the index first when it can answer one condition of
                            // several - as in the chain that produces a value above.
                            let mut may_index = position == 0;
                            let rest;
                            let lambda = match Some(came_from).filter(|_| may_index).and_then(|base| {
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

    /// The node a reference names, and the path walked to reach it.
    ///
    /// The path is what lets a read be recorded against whatever is being worked out - see
    /// `dependencies`. It comes back empty when there is nothing meaningful to record: a name
    /// bound to a list element inside a lambda has no path of its own, and needs none, because
    /// the list it came from was resolved by one of the other branches and a read of the list
    /// covers everything in it - unless the chain said which list the element is an entry of,
    /// when it is the path below every entry, `list/*/field` - see `BoundValue::Node`.
    fn resolve_path_and_node<'a>(
        path: &[String],
        context: &'a EvaluationContext,
    ) -> Option<(Vec<String>, &'a OverseerNode)> {
        Self::follow_path_and_node(path, context).or_else(|| {
            let (at, rest) = Self::past_a_copy(path, context)?;
            Self::follow_from_ancestors(&at, &rest, context.document_root)
        })
    }

    fn follow_path_and_node<'a>(
        path: &[String],
        context: &'a EvaluationContext,
    ) -> Option<(Vec<String>, &'a OverseerNode)> {
        if path.is_empty() {
            return None;
        }
        if path[0] == "/" {
            // Nearest ancestor that has the first segment as a child, else the document root.
            let segments = &path[1..];
            if segments.is_empty() {
                return None;
            }
            let mut start = context.current_node;
            let mut walked: Vec<String> = context.node_path.clone();
            let mut p_end = context.node_path.len();
            let mut found = false;
            while p_end > 0 {
                if let Some(candidate) = Self::resolve_path_to_node(
                    &context.node_path[..p_end].to_vec(),
                    context.document_root,
                ) {
                    if candidate
                        .get_accessible_children()
                        .into_iter()
                        .find_step(&segments[0]).is_some()
                    {
                        start = candidate;
                        walked = context.node_path[..p_end].to_vec();
                        found = true;
                        break;
                    }
                }
                p_end -= 1;
            }
            let mut skip_first = false;
            if !found {
                if let Some(root_match) =
                    FormulaEvaluator::top_level(context.document_root).find_step(&segments[0])
                {
                    start = root_match;
                    walked = vec![segments[0].clone()];
                    skip_first = true;
                }
            }
            let mut current = start;
            let start_idx = if skip_first { 1 } else { 0 };
            for seg in &segments[start_idx..] {
                current = current
                    .get_accessible_children()
                    .into_iter()
                    .find_step(seg)?;
                walked.push(step_name(seg));
            }
            return Some((walked, current));
        }
        if let Some((hops, idx)) = Self::steps_up(path) {
            if context.node_path.len() < hops {
                return None;
            }
            let ancestor_segments = &context.node_path[..context.node_path.len() - hops];
            let mut current = Self::resolve_path_to_node(ancestor_segments, context.document_root)?;
            let mut walked: Vec<String> = ancestor_segments.to_vec();
            for seg in &path[idx..] {
                current = current
                    .get_accessible_children()
                    .into_iter()
                    .find_step(seg)?;
                walked.push(step_name(seg));
            }
            return Some((walked, current));
        }
        // A name bound to a list element. No path, by design - see the note above - unless a
        // method chain said which list it is an entry of, when the read is of every entry's.
        if let Some(BoundValue::Node(start, list)) = context.var_bindings.get(&path[0]) {
            let mut current = *start;
            for seg in &path[1..] {
                current = current
                    .get_accessible_children()
                    .into_iter()
                    .find_step(seg)?;
            }
            let walked = match list {
                Some(list) => list
                    .iter()
                    .cloned()
                    .chain(std::iter::once(crate::dependencies::EVERY_ENTRY.to_string()))
                    .chain(path[1..].iter().cloned())
                    .collect(),
                None => Vec::new(),
            };
            return Some((walked, current));
        }
        Self::follow_from_ancestors(&context.node_path, path, context.document_root)
    }

    /// The nearest ancestor from which the whole path can be followed, and where that lands.
    fn follow_from_ancestors<'a>(
        from: &[String],
        path: &[String],
        root: &'a [OverseerNode],
    ) -> Option<(Vec<String>, &'a OverseerNode)> {
        let mut end = from.len();
        while end > 0 {
            if let Some(mut node) = Self::resolve_path_to_node(&from[..end], root) {
                let mut walked: Vec<String> = from[..end].to_vec();
                let mut ok = true;
                for seg in path {
                    if let Some(next) = node
                        .get_accessible_children()
                        .into_iter()
                        .find_step(seg)
                    {
                        node = next;
                        walked.push(step_name(seg));
                    } else {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    return Some((walked, node));
                }
            }
            end -= 1;
        }
        // Then the top, which is no ancestor's child: a document's top-level nodes, and the copies
        // of the contexts it sees there - its own and the environment's, `host/themes`. A copy
        // before anything else so named, as `find_node_by_name` has it, and never a declaration,
        // which is worked out only in its copies.
        let (first, rest) = path.split_first()?;
        let top = Self::top_level(root)
            .find(|n| crate::contexts::is_copy(n) && &n.name == first)
            .or_else(|| {
                root.iter()
                    .find(|n| !crate::contexts::is_context(n) && &n.name == first)
            })?;
        let mut node = top;
        let mut walked = vec![top.name.clone()];
        for seg in rest {
            node = node
                .get_accessible_children()
                .into_iter()
                .find_step(seg)?;
            walked.push(step_name(seg));
        }
        Some((walked, node))
    }

    /// The child of this node reachable by name, without allocating a list of them all.
    ///
    /// The same rule `get_accessible_children` follows: a transparent child is not itself
    /// reachable, but everything under it is.
    fn accessible_child<'n>(node: &'n OverseerNode, name: &str) -> Option<&'n OverseerNode> {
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

    /// `node/field`, when it can be answered by reading rather than by evaluating.
    ///
    /// `None` means "ask the general path" - the field is not a child, or its value is a formula
    /// that has not been worked out yet. Both are handled there and neither is worth duplicating.
    /// Which entries of a list hold `wanted` in `field`, by position.
    ///
    /// `None` means "walk it yourself", never "nothing matched", so a list the index cannot
    /// describe is answered exactly as it was before this existed. `build` is only called the
    /// first time this list and field are asked about during a pass.
    fn positions_holding(
        base: usize,
        field: &str,
        wanted: &OverseerValue,
        build: impl FnOnce() -> Option<EqualityIndex>,
    ) -> Option<Vec<usize>> {
        let OverseerValue::String(wanted) = wanted else {
            return None;
        };
        Self::with_index_cache(|slot| {
            // No pass running: nothing is holding the document still, so nothing is indexed.
            let cache = slot.as_mut()?;
            let key = (base, field.to_string());
            if !cache.contains_key(&key) {
                cache.insert(key.clone(), build());
            }
            cache
                .get(&key)?
                .as_ref()
                .map(|index| index.get(wanted).cloned().unwrap_or_default())
        })
    }

    /// Group nodes by the string held in one of their fields.
    ///
    /// Gives up on the whole list as soon as one entry does not hold a string there - because it
    /// has no value yet, or holds a number. Equality across types is not transitive, so an index
    /// built over a mixture would answer differently from the walk it stands in for, and a filter
    /// that quietly returns the wrong rows is worse than a slow one.
    fn index_of_nodes(nodes: &[&OverseerNode], field: &str) -> Option<EqualityIndex> {
        let mut index = EqualityIndex::new();
        for (at, node) in nodes.iter().enumerate() {
            match Self::field_already_known(node, field) {
                Some(OverseerValue::String(held)) => index.entry(held).or_default().push(at),
                _ => return None,
            }
        }
        Some(index)
    }

    /// The same, for a chain that carries plain values alongside nodes. A value has no fields, so
    /// one anywhere in the list means it cannot be indexed.
    fn index_of_items(list: &[ListItem], field: &str) -> Option<EqualityIndex> {
        let mut index = EqualityIndex::new();
        for (at, item) in list.iter().enumerate() {
            let ListItem::Node(node) = item else {
                return None;
            };
            match Self::field_already_known(node, field) {
                Some(OverseerValue::String(held)) => index.entry(held).or_default().push(at),
                _ => return None,
            }
        }
        Some(index)
    }

    /// The same, grouped by what a function of the entry gives for each - see `IndexedBy`. An
    /// entry the function cannot be worked out for is left out, as the walk leaves out an entry
    /// its predicate fails on; one it gives anything but a string for means the list cannot be
    /// indexed, as for a field.
    fn index_of_items_by(
        list: &[ListItem],
        by: &IndexedBy,
        entries: &Option<std::rc::Rc<[String]>>,
        context: &EvaluationContext,
    ) -> Option<EqualityIndex> {
        let function = match by {
            IndexedBy::Field(field) => return Self::index_of_items(list, field),
            IndexedBy::Function(function) => function,
        };
        let mut index = EqualityIndex::new();
        for (at, item) in list.iter().enumerate() {
            let ListItem::Node(node) = item else {
                return None;
            };
            match Self::eval_lambda_over(function, None, Some(*node), None, entries, context) {
                Ok(OverseerValue::String(held)) => index.entry(held).or_default().push(at),
                Ok(_) => return None,
                Err(_) => {}
            }
        }
        Some(index)
    }

    /// A predicate of the shape `f(x) == "..."`, once the hoist has made the other side a string:
    /// what to index the list by, and the string. `f` reads only its entry's own fields, through
    /// functions of nothing else - as a summary's key does, see `summarised` - so what it gives
    /// for an entry is the same for every reader during a pass. A bare field is
    /// `direct_field_comparison`'s.
    fn entry_function_comparison(lambda: &FormulaExpression) -> Option<(IndexedBy, OverseerValue)> {
        let FormulaExpression::Lambda { params, body } = lambda else {
            return None;
        };
        let [param] = params.as_slice() else { return None };
        let FormulaExpression::BinaryOp { left, operator: BinaryOperator::Equal, right } = body.as_ref() else {
            return None;
        };
        let (side, wanted) = match (left.as_ref(), right.as_ref()) {
            (side, FormulaExpression::StringLiteral(wanted)) | (FormulaExpression::StringLiteral(wanted), side) => {
                (side, wanted)
            }
            _ => return None,
        };
        if matches!(side, FormulaExpression::PathReference(path) if path.len() == 2)
            || !Self::mentions_binding(side, param)
            || !Self::reads_only_its_entry(side, params, &mut Vec::new())
        {
            return None;
        }
        let function = FormulaExpression::Lambda { params: params.clone(), body: Box::new(side.clone()) };
        Some((IndexedBy::Function(function), OverseerValue::String(wanted.clone())))
    }

    /// For a predicate of conditions joined by `&&`, one of them a field held equal to a string:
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
    /// answers only when every entry holds a string there, as for the single comparison. `None`
    /// means walk it.
    ///
    /// With `functions`, a condition comparing a function of the entry's own fields with a string,
    /// `day(x/finished_at) == ../day_key`, is answered from an index of what that function gives.
    fn narrowed_by_an_indexed_condition(
        base: usize,
        lambda: &FormulaExpression,
        context: &EvaluationContext,
        functions: bool,
        build: impl FnOnce(&IndexedBy) -> Option<EqualityIndex>,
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
        let (indexed, (by, wanted)) = conditions.iter().enumerate().find_map(|(i, condition)| {
            let alone = alone(condition);
            let hoisted = Self::with_invariant_side_resolved(&alone, context);
            let hoisted = hoisted.as_ref().unwrap_or(&alone);
            match Self::direct_field_comparison(hoisted) {
                Some((field, BinaryOperator::Equal, wanted @ OverseerValue::String(_), _)) => {
                    Some((i, (IndexedBy::Field(field), wanted)))
                }
                Some(_) => None,
                None if functions => Self::entry_function_comparison(hoisted).map(|found| (i, found)),
                None => None,
            }
        })?;
        let at = Self::positions_holding(base, &by.name(), &wanted, || build(&by))?;
        let rest = conditions
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != indexed)
            .map(|(_, condition)| (*condition).clone())
            .reduce(|left, right| FormulaExpression::BinaryOp {
                left: Box::new(left),
                operator: BinaryOperator::And,
                right: Box::new(right),
            })?;
        Some((at, alone(&rest)))
    }

    /// The conditions an `&&` joins, however it is bracketed.
    fn conditions_of<'e>(expr: &'e FormulaExpression, out: &mut Vec<&'e FormulaExpression>) {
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

    /// The field of an entry a keyed lookup compares, read without counting as reaching the
    /// entry: a lookup reads every entry's key to find one, and only the one found is reached -
    /// see `resolver::note_reached`.
    fn key_of<'n>(entry: &'n OverseerNode, key: &str) -> Option<&'n OverseerNode> {
        Self::accessible_child(entry, key)
    }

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
    fn summarised(calls: &[MethodCall]) -> Option<Summarised> {
        let (last, steps) = calls.split_last()?;
        let mapped = steps.iter().any(|c| c.name == "map");
        let projection = match (last.name.as_str(), last.args.as_slice()) {
            ("count", []) => None,
            ("sum" | "avg" | "average", []) | ("min" | "max", []) if mapped => None,
            ("sum" | "avg" | "average", [lambda @ FormulaExpression::Lambda { params, .. }]) if params.len() == 1 => {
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
                let Some(read) = of_entry(side) else { return None };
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
        Some(Summarised { keyed, steps: kept, projection, fields, name })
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
    fn reads_only_its_entry(expr: &FormulaExpression, params: &[String], fields: &mut Vec<String>) -> bool {
        // Functions of their arguments alone. `today`, `now`, `minutes_since` and the like read
        // the clock, `depth` and `index` the list around the entry, `random` a seed.
        const PURE: &[&str] = &[
            "date_add_hours",
            "date_add_days",
            "same_day",
            "day",
            "week",
            "month",
            "year",
            "weekday",
            "day_of_month",
            "month_of",
            "millis_since_epoch",
            "minutes_of_day",
        ];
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
                PURE.contains(&name.as_str()) && args.iter().all(|a| Self::reads_only_its_entry(a, params, fields))
            }
            FormulaExpression::Conditional { condition, then_branch, else_branch } => {
                Self::reads_only_its_entry(condition, params, fields)
                    && Self::reads_only_its_entry(then_branch, params, fields)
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
    fn unread_values(
        list: &OverseerNode,
        written: &[&OverseerNode],
        chain: &Summarised,
        context: &EvaluationContext,
    ) -> Result<Vec<OverseerValue>, String> {
        let (template_key, template) =
            crate::partsums::template_of(list).ok_or_else(|| "its entries' template is not known".to_string())?;
        let kept_as = format!("{} | {}", template_key, chain.name);
        let reader = match &chain.keyed {
            Some((_, side, ..)) => Some(Self::evaluate_expression(side, context).unwrap_or(OverseerValue::Null)),
            None => None,
        };
        let equal = |held: &OverseerValue, wanted: &OverseerValue, on_left: bool| {
            let verdict = if on_left {
                Self::apply_binary_operator(held, &BinaryOperator::Equal, wanted)
            } else {
                Self::apply_binary_operator(wanted, &BinaryOperator::Equal, held)
            };
            verdict.ok().and_then(|v| Self::value_to_bool(&v).ok()).unwrap_or(false)
        };
        let mut summaries = Vec::new();
        if !written.is_empty() {
            summaries.push(crate::partsums::summary_of_held(&kept_as, written, || {
                Self::summary_of(written.iter().copied(), &template, chain, context)
            }));
        }
        for (file, stamp) in crate::parts::unread_stamps(list) {
            let summary = crate::partsums::summary(&kept_as, file, stamp, |entries| {
                Self::summary_of(entries.iter(), &template, chain, context)
            })
            .ok_or_else(|| "one of its parts cannot be read".to_string())?;
            summaries.push(summary);
        }
        let mut out = Vec::new();
        for summary in summaries {
            if let Some(why) = &summary.cannot {
                return Err(why.clone());
            }
            match (&chain.keyed, &reader) {
                (Some((_, _, on_left, _)), Some(wanted)) => {
                    if let OverseerValue::String(wanted) = wanted {
                        out.extend(summary.by_key.get(wanted).into_iter().flatten().cloned());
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

    /// The summary of one part's entries for a chain: each entry made from the template as far as
    /// the chain reads it, and run through the chain's steps.
    fn summary_of<'e>(
        entries: impl Iterator<Item = &'e OverseerNode>,
        template: &OverseerNode,
        chain: &Summarised,
        context: &EvaluationContext,
    ) -> crate::partsums::Summary {
        let mut summary = crate::partsums::Summary::default();
        let cut = crate::partsums::cut_down(template, &chain.fields);
        for written in entries {
            let entry = crate::partsums::made_from(&cut, &chain.fields, written, context.document_root);
            for field in &chain.fields {
                if Self::accessible_child(&entry, field).is_some_and(Self::worked_out) {
                    summary.cannot = Some(format!("its entries' field '{}' is worked out by a formula", field));
                    return summary;
                }
            }
            let Some(value) = Self::through_the_steps(&entry, chain, context) else { continue };
            match &chain.keyed {
                // A key that cannot be worked out leaves the entry out, as the walk's filter
                // would when its comparison fails.
                Some((side, _, _, false)) => match Self::eval_lambda(side, None, Some(&entry), None, context) {
                    Ok(OverseerValue::String(held)) => summary.by_key.entry(held).or_default().push(value),
                    Ok(held) => summary.odd.push((held, value)),
                    Err(_) => {}
                },
                // Kept under each tag it holds, once however often it holds it: the walk's
                // `count() > 0` counts the entry once too. An entry without the field holds none.
                Some((FormulaExpression::Lambda { body, .. }, _, _, true)) => {
                    let FormulaExpression::PathReference(path) = body.as_ref() else { continue };
                    let Some(held) = Self::accessible_child(&entry, &path[1]) else { continue };
                    if held.node_type != "tags" {
                        summary.cannot = Some(format!("its entries' field '{}' is not a tags field", path[1]));
                        return summary;
                    }
                    let mut tags: Vec<String> = Vec::new();
                    for item in Self::items_of(held) {
                        if let ListItem::Value(OverseerValue::String(tag)) = item {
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
    fn worked_out(node: &OverseerNode) -> bool {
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
                item = ListItem::Value(got.unwrap_or_else(|_| OverseerValue::Null));
            }
        }
        Some(match (&chain.projection, item) {
            (Some(projection), item) => run(projection, &item).unwrap_or(OverseerValue::Null),
            (None, ListItem::Value(v)) => v,
            (None, ListItem::Node(_)) => OverseerValue::Null,
        })
    }

    /// The keys a list's parts not read hold, for `fresh_key`.
    fn unread_keys(list: &OverseerNode, key: &str, context: &EvaluationContext) -> Result<Vec<String>, String> {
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
        };
        Ok(Self::unread_values(list, &[], &chain, context)?.iter().map(Self::value_to_string).collect())
    }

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
            } else if first == "/" && !path.iter().any(|s| s == list || s == "..") {
                Some(path.to_vec())
            } else if params.contains(first) && !path.iter().any(|s| s == "..") {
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
                then_branch: Box::new(each(then_branch, beside)?),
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
    ) -> Result<Vec<(String, Vec<(String, String)>)>, String> {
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
                any(vec![condition.as_ref(), then_branch.as_ref(), else_branch.as_ref()])
            }
            FormulaExpression::PathFollow { base, segments } => {
                segments.iter().any(|s| says(s)) || Self::names_beyond_summaries(base, name)
            }
        }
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

    fn field_already_known(node: &OverseerNode, field: &str) -> Option<OverseerValue> {
        let child = Self::accessible_child(node, field)?;
        Self::value_of_node(child)
    }

    /// A predicate of the shape `x/field <op> literal`, in the pieces needed to run it directly.
    ///
    /// Only reached after the invariant side has been hoisted, which is what turns the other half
    /// into a literal. The flag says which side the field was on, because `<` does not mean the
    /// same thing read backwards.
    fn direct_field_comparison(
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
    fn mentions_binding(expr: &FormulaExpression, name: &str) -> bool {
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
                    || Self::mentions_binding(then_branch, name)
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
    fn with_invariant_side_resolved(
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

    fn eval_lambda(
        lambda_expr: &FormulaExpression,
        acc_value: Option<OverseerValue>,
        item_node: Option<&OverseerNode>,
        item_value: Option<OverseerValue>,
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        Self::eval_lambda_over(lambda_expr, acc_value, item_node, item_value, &None, context)
    }

    /// `eval_lambda`, for an entry of the list at `list` - see `BoundValue::Node`.
    fn eval_lambda_over(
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

/// Parse function calls like today() or days_since(arg1, arg2)
fn function_call(input: &str) -> IResult<&str, FormulaExpression> {
    use nom::multi::separated_list0;
    map(
        tuple((
            take_while1(|c: char| c.is_alphabetic() || c == '_'),
            delimited(
                char('('),
                opt(separated_list0(
                    delimited(multispace0, char(','), multispace0),
                    expression,
                )),
                char(')'),
            ),
        )),
        |(name, args_opt): (&str, Option<Vec<FormulaExpression>>)| {
            FormulaExpression::FunctionCall {
                name: name.to_string(),
                args: args_opt.unwrap_or_else(|| vec![]),
            }
        },
    )(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_document;
    use crate::resolver::resolve_document;

    #[test]
    fn test_pipeline_map_sum() {
        let input = r#"
        div Root {
            div Items {
                string a = 10
                string b = 20
                string c = 5
            }
            string total = $(Items.map(|x| x/value).sum())
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let total = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total")
            .unwrap();
        let computed = total.parameters.get("_computed_value").cloned().unwrap();
        assert_eq!(computed, OverseerValue::Integer(35));
    }

    #[test]
    fn test_pipeline_filter_map_first_lookup_by_key() {
        let input = r#"
        div Root {
            list Exercises (entry=<Exercise>) {
                - { string id = "a" string description = "Push Ups" }
                - { string id = "b" string description = "Squats" }
            }
            div Record {
                string exercise_id = "b"
                string description = $(/Exercises.filter(|x| x/id == ../exercise_id).map(|x| x/description).first(""))
            }
            div Exercise (hidden=true) {
                string id = ""
                string description = ""
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        // Navigate to Record/description
        let record = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "Record")
            .unwrap();
        let desc = record
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "description")
            .unwrap();
        let computed = desc.parameters.get("_computed_value").cloned().unwrap();
        assert_eq!(computed, OverseerValue::String("Squats".to_string()));
    }

    #[test]
    fn test_find_method_uses_list_key_and_path_follow() {
        let input = r#"
        div Root {
            div Exercise (hidden=true) {
                string id = ""
                string description = ""
            }
            list Exercises (entry=<Exercise>, key="id") {
                - { string id = "a" string description = "Push Ups" }
                - { string id = "b" string description = "Squats" }
            }
            div Record {
                string id = "b"
                string desc = $(/Exercises.find(../id)/description)
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let record = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "Record")
            .unwrap();
        let desc = record
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "desc")
            .unwrap();
        let computed = desc.parameters.get("_computed_value").cloned().unwrap();
        assert_eq!(computed, OverseerValue::String("Squats".to_string()));
    }

    #[test]
    fn test_sum_with_projection_over_template_list() {
        let input = r#"
        div Root {
            div MealRecord (hidden=true) {
                string description = ""
                int calories = 0
            }
            div WeightRecord (hidden=true) {
                list intake (entry=<MealRecord>)
                int total_calories = $(intake.sum(calories))
            }
            list History (entry=<WeightRecord>) {
                - {
                    list intake {
                        - { string description = "a" int calories = 100 }
                        - { string description = "b" int calories = 200 }
                    }
                }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let history = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "History")
            .unwrap();
        let day = history
            .get_accessible_children()
            .into_iter()
            .find(|c| c.node_type == "WeightRecord")
            .unwrap();
        let total = day
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total_calories")
            .unwrap();
        let computed = total.parameters.get("_computed_value").cloned().unwrap();
        assert_eq!(computed, OverseerValue::Integer(300));
    }

    #[test]
    fn test_find_with_integer_keys_and_string_lookup() {
        let input = r#"
        div Root {
            div Exercise (hidden=true) {
                int id = 0
                string description = ""
            }
            list Exercises (entry=<Exercise>, key="id") {
                - { int id = 1 string description = "One" }
                - { int id = 2 string description = "Two" }
            }
            div Record {
                // Lookup id provided as a string; should match integer id via relaxed equality
                string id = "2"
                string desc = $(/Exercises.find(../id)/description)
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let record = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "Record")
            .unwrap();
        let desc = record
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "desc")
            .unwrap();
        let computed = desc.parameters.get("_computed_value").cloned().unwrap();
        assert_eq!(computed, OverseerValue::String("Two".to_string()));
    }

    #[test]
    fn test_absolute_path_with_tab_and_find() {
        let input = r#"
        tab exercise_tracker {
            div ExerciseRecord {
                int eid = 2
                string description = $(/exercise_tracker/Exercises.find(eid)/description)
            }
            div (hidden=true) {
                div Exercise {
                    int id = 0
                    string description = ""
                }
            }
            list Exercises (entry=<Exercise>, key="id") {
                - { int id = 1 string description = "A" }
                - { int id = 2 string description = "B" }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let tab = &nodes[0];
        let record = tab
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "ExerciseRecord")
            .unwrap();
        let desc = record
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "description")
            .unwrap();
        let computed = desc.parameters.get("_computed_value").cloned().unwrap();
        assert_eq!(computed, OverseerValue::String("B".to_string()));
    }

    #[test]
    fn test_pipeline_filter_count() {
        let input = r#"
        div Root {
            div Items {
                string a (ok=true) = 1
                string b (ok=false) = 2
                string c (ok=true) = 3
            }
            string ok_count = $(Items.filter(|x| x/ok).count())
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let ok_count = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "ok_count")
            .unwrap();
        let computed = ok_count.parameters.get("_computed_value").cloned().unwrap();
        assert_eq!(computed, OverseerValue::Integer(2));
    }

    #[test]
    fn test_pipeline_reduce_sum() {
        let input = r#"
        div Root {
            div Items {
                string a = 4
                string b = 6
            }
            string total = $(Items.reduce(0, |acc, x| acc + x/value))
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let total = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total")
            .unwrap();
        let computed = total.parameters.get("_computed_value").cloned().unwrap();
        assert_eq!(computed, OverseerValue::Integer(10));
    }

    #[test]
    fn test_pipeline_count_only() {
        let input = r#"
        div Root {
            div Items {
                string a = 1
                string b = 2
                string c = 3
            }
            string cnt = $(Items.count())
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let root = &nodes[0];
        let cnt = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "cnt")
            .unwrap();
        let computed = cnt.parameters.get("_computed_value").cloned().unwrap();
        assert_eq!(computed, OverseerValue::Integer(3));
    }

    #[test]
    fn test_weight_tracker_total_calories_in_history_entries() {
        // Mirrors examples/weight_tracker/weight_tracker.os semantics for History entries
        let input = r#"
        tab weight {
            div (hidden=true) {
                div MealRecord {
                    string description = ""
                    float calories = 100
                }
                div WeightRecord {
                    timestamp date
                    float weight = 108.3
                    int total_calories = $(intake.sum(calories))
                    list intake (entry=<MealRecord>)
                    text commentary = ""
                }
            }
            list History (entry=<WeightRecord>) {
                - {
                    list intake {
                        - { string description = "a" float calories = 300 }
                        - { string description = "b" float calories = 150 }
                    }
                }
                - {
                    // no intake -> total_calories should be 0
                }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);
        let tab = &nodes[0];
        let history = tab
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "History")
            .unwrap();
        let mut items = history
            .get_accessible_children()
            .into_iter()
            .filter(|c| c.node_type == "WeightRecord");
        let first = items.next().unwrap();
        let first_total = first
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total_calories")
            .unwrap();
        let v1 = first_total
            .parameters
            .get("_computed_value")
            .cloned()
            .unwrap();
        assert_eq!(v1, OverseerValue::Integer(450));
        let second = items.next().unwrap();
        let second_total = second
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total_calories")
            .unwrap();
        let v2 = second_total
            .parameters
            .get("_computed_value")
            .cloned()
            .unwrap();
        assert_eq!(v2, OverseerValue::Integer(0));
    }

    #[test]
    fn test_template_instance_formulas_per_instance() {
        // Verify that formulas defined inside a template (Step) are evaluated per instance
        // after instantiation, so each Step gets its own complete/total task counts.
        let input = r#"
        div Task (hidden=true) {
            string task_description = ""
            checkbox complete = false
        }

        div Step (hidden=true) {
            string name = ""
            list StepTasks (entry=<../Task>)
            int complete_tasks = $(StepTasks.filter(|x| x/complete).count())
            int total_tasks = $(StepTasks.count())
        }

        list Steps (entry=<Step>) {
            - {
                string name = "Step A"
                list StepTasks (entry=<../Task>) {
                    - { string task_description = "A1" checkbox complete = true }
                    - { string task_description = "A2" checkbox complete = false }
                }
            }
            - {
                string name = "Step B"
                list StepTasks (entry=<../Task>) {
                    - { string task_description = "B1" checkbox complete = true }
                    - { string task_description = "B2" checkbox complete = true }
                    - { string task_description = "B3" checkbox complete = false }
                }
            }
        }
        "#;
        let mut nodes = parse_document(input).unwrap().1;
        resolve_document(&mut nodes);

        // Find the Steps list among top-level nodes
        let steps = nodes
            .iter()
            .find(|n| n.name == "Steps")
            .expect("Steps list not found at root");
        assert_eq!(steps.node_type, "list");
        assert_eq!(steps.name, "Steps");
        assert_eq!(steps.children.len(), 2);

        // First step instance should have 2 StepTasks
        let step_a = &steps.children[0];
        let a_steptasks = step_a
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "StepTasks")
            .unwrap();
        assert_eq!(a_steptasks.children.len(), 2);
        assert_eq!(a_steptasks.get_accessible_children().len(), 2);
        let a_complete = step_a
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "complete_tasks")
            .unwrap();
        let a_total = step_a
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total_tasks")
            .unwrap();
        assert_eq!(
            a_complete.parameters.get("_computed_value"),
            Some(&OverseerValue::Integer(1))
        );
        assert_eq!(
            a_total.parameters.get("_computed_value"),
            Some(&OverseerValue::Integer(2))
        );

        // Second step instance should have 3 StepTasks
        let step_b = &steps.children[1];
        let b_steptasks = step_b
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "StepTasks")
            .unwrap();
        assert_eq!(b_steptasks.children.len(), 3);
        assert_eq!(b_steptasks.get_accessible_children().len(), 3);
        let b_complete = step_b
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "complete_tasks")
            .unwrap();
        let b_total = step_b
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "total_tasks")
            .unwrap();
        assert_eq!(
            b_complete.parameters.get("_computed_value"),
            Some(&OverseerValue::Integer(2))
        );
        assert_eq!(
            b_total.parameters.get("_computed_value"),
            Some(&OverseerValue::Integer(3))
        );
    }

    #[test]
    fn test_pipeline_filter_count_with_wrapper_div() {
        // Ensure variable-anchored path x/complete works when 'complete' is nested under a wrapper
        let input = r#"
        div Root {
            list Items {
                - { div card { checkbox complete = true } }
                - { div card { checkbox complete = false } }
                - { div card { checkbox complete = true } }
            }
            int done = $(Items.filter(|x| x/complete).count())
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let done = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "done")
            .unwrap();
        let computed = done.parameters.get("_computed_value").cloned().unwrap();
        assert_eq!(computed, OverseerValue::Integer(2));
    }

    #[test]
    fn test_latest_timestamp_via_history_filter_map_max() {
        // Verify that max() works on timestamps to compute latest record time for an exercise id
        let input = r#"
        div Root {
            div Exercise (hidden=true) {
                int id = 2
                timestamp last_done = $(/History.filter(|x| x/eid == ../id).map(|x| x/time).max())
            }
            div ExerciseRecord (hidden=true) {
                int eid = 0
                timestamp time = now()
            }
            list History (entry=<ExerciseRecord>) {
                - { int eid = 1 timestamp time = "2025-08-10T19:33:55.706634+00:00" }
                - { int eid = 2 timestamp time = "2025-08-12T09:20:47.374048300+00:00" }
                - { int eid = 2 timestamp time = "2025-08-12T10:53:02.760779800+00:00" }
            }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let ex = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "Exercise")
            .unwrap();
        let last_done = ex
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "last_done")
            .unwrap();
        let computed = last_done
            .parameters
            .get("_computed_value")
            .cloned()
            .unwrap();
        assert_eq!(
            computed,
            OverseerValue::String("2025-08-12T10:53:02.760779800+00:00".to_string())
        );
    }

    #[test]
    fn test_circular_dependency_yields_null() {
        let input = r#"
        div Root {
            int a = $(b)
            int b = $(a)
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let a = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "a")
            .unwrap();
        let b = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "b")
            .unwrap();
        // Both should resolve to Null due to cycle
        assert_eq!(
            a.parameters.get("_computed_value").cloned(),
            Some(OverseerValue::Null)
        );
        assert_eq!(
            b.parameters.get("_computed_value").cloned(),
            Some(OverseerValue::Null)
        );
    }

    #[test]
    fn test_fallback_used_when_value_null() {
        let input = r#"
        div Root {
            string name (fallback="Untitled") = null
            string shown = $(name)
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let name = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "name")
            .unwrap();
        // Effective value should use fallback
        let eff = name
            .parameters
            .get("_computed_value")
            .or_else(|| name.parameters.get("_computed_fallback"))
            .cloned();
        assert_eq!(eff, Some(OverseerValue::String("Untitled".to_string())));
        // And the dependent should see the same string
        let shown = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "shown")
            .unwrap();
        assert_eq!(
            shown.parameters.get("_computed_value").cloned(),
            Some(OverseerValue::String("Untitled".to_string()))
        );
    }

    #[test]
    fn test_elvis_operator_shortcut() {
        let input = r#"
        div Root {
            string a = null
            string b = $(a ?: "x")
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let b = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "b")
            .unwrap();
        assert_eq!(
            b.parameters.get("_computed_value").cloned(),
            Some(OverseerValue::String("x".to_string()))
        );
    }

    #[test]
    fn test_elvis_with_false_boolean_falls_back() {
        let content = r#"
        div Root {
            bool a = false
            string b = $(a ?: "x")
        }
        "#;
        let mut nodes = crate::parser::parse_document(content).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let b = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "b")
            .unwrap();
        let eff = b
            .parameters
            .get("_computed_value")
            .or_else(|| b.parameters.get("_computed_fallback"))
            .cloned();
        match eff {
            Some(OverseerValue::String(s)) => assert_eq!(s, "x"),
            other => panic!("unexpected value: {:?}", other),
        }
    }

    #[test]
    fn test_elvis_with_zero_integer_falls_back() {
        let content = r#"
        div Root {
            int a = 0
            int b = $(a ?: 42)
        }
        "#;
        let mut nodes = crate::parser::parse_document(content).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let b = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "b")
            .unwrap();
        let eff = b
            .parameters
            .get("_computed_value")
            .or_else(|| b.parameters.get("_computed_fallback"))
            .cloned();
        match eff {
            Some(OverseerValue::Integer(i)) => assert_eq!(i, 42),
            other => panic!("unexpected value: {:?}", other),
        }
    }

    #[test]
    fn test_elvis_with_empty_string_falls_back() {
        let content = r#"
        div Root {
            string a = ""
            string b = $(a ?: "fallback")
        }
        "#;
        let mut nodes = crate::parser::parse_document(content).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let b = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "b")
            .unwrap();
        let eff = b
            .parameters
            .get("_computed_value")
            .or_else(|| b.parameters.get("_computed_fallback"))
            .cloned();
        match eff {
            Some(OverseerValue::String(s)) => assert_eq!(s, "fallback"),
            other => panic!("unexpected value: {:?}", other),
        }
    }

    #[test]
    fn test_elvis_with_nonempty_string_keeps_value() {
        let content = r#"
        div Root {
            string a = "hello"
            string b = $(a ?: "fallback")
        }
        "#;
        let mut nodes = crate::parser::parse_document(content).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let b = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "b")
            .unwrap();
        let eff = b
            .parameters
            .get("_computed_value")
            .or_else(|| b.parameters.get("_computed_fallback"))
            .cloned();
        match eff {
            Some(OverseerValue::String(s)) => assert_eq!(s, "hello"),
            other => panic!("unexpected value: {:?}", other),
        }
    }

    #[test]
    fn test_top_level_reference_and_path_multiplication() {
        // Verifies: int a1 = $(b1*D/c1) resolves at the document root
        let input = r#"
        div Root {
            int a1 = $(b1*D/c1)
            int b1 = 2
            div D { int c1 = 10 }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let a1 = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "a1")
            .unwrap();
        let v = a1.parameters.get("_computed_value").cloned().unwrap();
        assert_eq!(v, OverseerValue::Integer(20));
    }

    #[test]
    fn test_mealcalc_calories_fallback_uses_nested_path() {
        // Minimal repro of weight_tracker MealCalc scenario
        let input = r#"
        div MealCalc {
            float calories (fallback=$(item*per_item/cal)) = null
            int item = 1
            div per_item {
                int cal (fallback=$(weight)) = null
                float weight = 100
            }
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let meal = &nodes[0];
        let calories = meal
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "calories")
            .unwrap();
        // Effective value should come from fallback: item(1) * per_item/cal(100) = 100
        let eff = calories
            .parameters
            .get("_computed_value")
            .or_else(|| calories.parameters.get("_computed_fallback"))
            .cloned()
            .unwrap();
        match eff {
            OverseerValue::Integer(i) => assert_eq!(i, 100),
            OverseerValue::Float(f) => assert!((f - 100.0).abs() < 1e-9),
            other => panic!("unexpected value for calories: {:?}", other),
        }
    }

    #[test]
    fn test_top_level_roots_field_and_path_resolution() {
        // Reproduce examples/basic/fallback_formulas.os top-level case (no enclosing container)
        let input = r#"
        int a1 = $(b1*D/c1)
        int b1 = 2
        div D { int c1 = 10 }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        // Find the 'a1' node among top-level roots
        let a1 = nodes
            .iter()
            .find(|n| n.name == "a1")
            .expect("a1 not found at root");
        let v = a1.parameters.get("_computed_value").cloned().unwrap();
        assert_eq!(v, OverseerValue::Integer(20));
    }

    #[test]
    fn test_date_add_days_on_date_and_timestamp() {
        let input = r#"
        div Root {
            date d1 = $(date_add_days("2024-08-10", 2))
            timestamp t1 = $(date_add_days("2024-08-10T05:30:00Z", 1))
            date d2 = $(date_add_days("2024-08-10", -10))
        }
        "#;
        let mut nodes = crate::parser::parse_document(input).unwrap().1;
        crate::resolver::resolve_document(&mut nodes);
        let root = &nodes[0];
        let d1 = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "d1")
            .unwrap();
        let t1 = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "t1")
            .unwrap();
        let d2 = root
            .get_accessible_children()
            .into_iter()
            .find(|c| c.name == "d2")
            .unwrap();
        assert_eq!(
            d1.parameters.get("_computed_value"),
            Some(&OverseerValue::Date("2024-08-12".to_string()))
        );
        match t1.parameters.get("_computed_value").cloned().unwrap() {
            OverseerValue::Timestamp(s) => assert!(s.starts_with("2024-08-11T")),
            other => panic!("unexpected: {:?}", other),
        }
        assert_eq!(
            d2.parameters.get("_computed_value"),
            Some(&OverseerValue::Date("2024-07-31".to_string()))
        );
    }
}
