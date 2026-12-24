use crate::marks;
use crate::types::{OverseerError, OverseerNode, OverseerValue};
use self::pass::CIRCLES_CUT;

/// What the clock is called in the dependency graph. Not a name any node can carry.
pub const CLOCK: &str = "@clock";
/// Where a press reads the entry it has taken away - see `FormulaEvaluator::keep_the_pressed_entry`.
/// Not a name any node can carry either, so no path the resolver builds starts with it.
pub const PRESSED_ENTRY: &str = "@pressed";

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

mod frames;
mod functions;
mod grids;
mod indexes;
mod methods;
mod parse;
mod pass;
mod paths;
mod summaries;
mod values;
mod vocabulary;
#[cfg(test)]
mod unit_tests;

pub use self::frames::KeptMount;
pub use self::pass::{ClockPin, IndexesHeld, Pass, PressScope, Reads};
pub(crate) use self::parse::{formula_end, never_closed};

/// A value bound in lambda evaluation: either a node reference or a value
#[derive(Debug, Clone)]
pub enum BoundValue<'a> {
    /// A node, and the path of the list it is an entry of when a method chain handed it to a
    /// lambda: what is read through it is then recorded as read of every entry of that list -
    /// see `dependencies::note_read_of_every_entry`.
    Node(&'a OverseerNode, Option<std::rc::Rc<[String]>>),
    Value(OverseerValue),
}

/// The key of an entry a vocabulary names, and what its other fields say, each by its name - see
/// `FormulaEvaluator::unread_vocabulary`.
pub type VocabularyEntry = (String, Vec<(String, String)>);

/// Context for formula evaluation, tracking current position in document tree
#[derive(Debug, Clone)]
pub struct EvaluationContext<'a> {
    pub current_node: &'a OverseerNode,
    pub parent_node: Option<&'a OverseerNode>,
    pub document_root: &'a [OverseerNode],
    pub node_path: Vec<String>, // Path from root to current node for debugging
    pub var_bindings: std::collections::HashMap<String, BoundValue<'a>>, // lambda variables
    pub reads: Reads<'a>, // the pass it is worked out in, if one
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
        /// None in `a ?: b`, whose answer is the condition's own.
        then_branch: Option<Box<FormulaExpression>>,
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

impl<'a> EvaluationContext<'a> {
    /// Construct a basic context from the document root and a logical path.
    /// Note: current_node defaults to the first root node; parent_node is None.
    /// Resolver sets the correct current/parent when recursing.
    pub fn new(node_path: Vec<String>, document_root: &'a [OverseerNode]) -> Self {
        Self::at_path(node_path, document_root, Reads::alone())
    }

    /// The same, worked out by `reads`.
    pub fn at_path(node_path: Vec<String>, document_root: &'a [OverseerNode], reads: Reads<'a>) -> Self {
        let (document_root, node_path) = Self::in_its_own_document(document_root, node_path, &reads);
        let current = document_root
            .first()
            .expect("document_root must not be empty when building EvaluationContext");
        // Resolve current node by following node_path from root when possible
        let current_node =
            FormulaEvaluator::resolve_path_to_node(&node_path, document_root, &reads).unwrap_or(current);
        Self {
            current_node,
            parent_node: None,
            document_root,
            node_path,
            var_bindings: std::collections::HashMap::new(),
            reads,
        }
    }

    /// Construct a context using a direct reference to the current node.
    /// This avoids ambiguity when there are duplicate names under the same parent (e.g., template instances in lists).
    pub fn new_with_current(
        current_node: &'a OverseerNode,
        node_path: Vec<String>,
        document_root: &'a [OverseerNode],
    ) -> Self {
        Self::of_node(current_node, None, node_path, document_root, Reads::alone())
    }

    /// Construct a context with explicit parent reference.
    pub fn new_with_current_and_parent(
        current_node: &'a OverseerNode,
        parent_node: Option<&'a OverseerNode>,
        node_path: Vec<String>,
        document_root: &'a [OverseerNode],
    ) -> Self {
        Self::of_node(current_node, parent_node, node_path, document_root, Reads::alone())
    }

    /// The same, worked out by `reads`.
    pub fn of_node(
        current_node: &'a OverseerNode,
        parent_node: Option<&'a OverseerNode>,
        node_path: Vec<String>,
        document_root: &'a [OverseerNode],
        reads: Reads<'a>,
    ) -> Self {
        let (document_root, node_path) = Self::in_its_own_document(document_root, node_path, &reads);
        Self {
            current_node,
            parent_node,
            document_root,
            node_path,
            var_bindings: std::collections::HashMap::new(),
            reads,
        }
    }

    /// Where a formula of the node at `node_path` is worked out: in its own document when a mount
    /// brought it in - see `Boundary` - and otherwise where it is.
    fn in_its_own_document(
        document_root: &'a [OverseerNode],
        node_path: Vec<String>,
        reads: &Reads<'a>,
    ) -> (&'a [OverseerNode], Vec<String>) {
        match FormulaEvaluator::in_its_own_document(&node_path, document_root, reads) {
            Some((frame, own)) => (frame, own),
            None => (document_root, node_path),
        }
    }

    /// This context where it stands, worked out in `pass`, which is over its document.
    pub fn within<'b>(&self, pass: &'b Pass) -> EvaluationContext<'b>
    where
        'a: 'b,
    {
        EvaluationContext { reads: Reads::of(pass, self.document_root), ..self.clone() }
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
            reads: self.reads.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum ListItem<'a> {
    Node(&'a OverseerNode),
    Value(OverseerValue),
}

impl FormulaEvaluator {
    /// What a formula is known by while it is under way - see `UnderWay::formulas`.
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
    fn value_for_unset(
        params: &crate::types::Params,
    ) -> Option<&OverseerValue> {
        if let Some(fb) = params.get(marks::COMPUTED_FALLBACK) {
            if Self::answered(fb) {
                return Some(fb);
            }
        } else if let Some(fb_raw) = params.get("fallback") {
            // A literal fallback needs no evaluating, so it is usable before any pass has run.
            if !matches!(fb_raw, OverseerValue::Formula(_)) && Self::answered(fb_raw) {
                return Some(fb_raw);
            }
        }
        if let Some(default) = params.get(marks::COMPUTED_DEFAULT) {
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
            if let Some(comp) = params.get(marks::COMPUTED_VALUE) {
                return Some(comp);
            }
            // Do NOT return the raw Formula here; let callers evaluate it when needed - and they
            // do, as they can, which is not always where the value lives. See `doubts`.
            if let Some(OverseerValue::Formula(f)) = params.get("value") {
                let f = f.clone();
                Self::doubt_about(move || format!("value not worked out: {}", f.chars().take(60).collect::<String>()));
            }
            None
        } else {
            let shadow = marks::computed_of(key);
            if let Some(v) = params.get(&shadow) {
                return Some(v);
            }
            let raw = params.get(key);
            // The raw formula, for the caller to work out wherever it happens to be - see `doubts`.
            if let Some(OverseerValue::Formula(f)) = raw {
                let (k, f) = (key.to_string(), f.clone());
                Self::doubt_about(move || format!("parameter {} not worked out: {}", k, f.chars().take(50).collect::<String>()));
            }
            raw
        }
    }

    /// Compute a node's effective value, including evaluating fallback formulas when value is Null.
    pub fn get_effective_value_for_node(
        node: &OverseerNode,
        path: &[String],
        document_root: &[OverseerNode],
    ) -> Result<OverseerValue, OverseerError> {
        Self::effective_value(node, path, document_root, &Reads::alone())
    }

    /// The same, worked out by `reads`.
    fn effective_value(
        node: &OverseerNode,
        path: &[String],
        document_root: &[OverseerNode],
        reads: &Reads,
    ) -> Result<OverseerValue, OverseerError> {
        // Every read of another node's value arrives here with the path it was found at, whether
        // it was named absolutely, relatively, or as a bare name found on an ancestor. One hook
        // for all of them - see `dependencies`.
        crate::dependencies::note_read(path);
        // 1) Computed shadow takes precedence
        if let Some(comp) = node.parameters.get(marks::COMPUTED_VALUE) {
            return Ok(comp.clone());
        }
        // 2) Raw value handling
        if let Some(raw) = node.parameters.get("value") {
            match raw {
                OverseerValue::Formula(f) => {
                    let ctx = EvaluationContext::of_node(node, None, path.to_vec(), document_root, reads.clone());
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
                    return Ok(Self::work_out_once(path, "value", reads, || {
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
                        [("fallback", marks::COMPUTED_FALLBACK), ("default", marks::COMPUTED_DEFAULT)]
                    {
                        let offered = match node.parameters.get(shadow) {
                            Some(stored) => Some(stored.clone()),
                            None => match node.parameters.get(declared) {
                                Some(OverseerValue::Formula(f)) => {
                                    Self::work_out_once(path, declared, reads, || {
                                        let ctx = EvaluationContext::of_node(
                                            node,
                                            None,
                                            path.to_vec(),
                                            document_root,
                                            reads.clone(),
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
        if let Some(fb) = node.parameters.get(marks::COMPUTED_FALLBACK) {
            return Ok(fb.clone());
        }
        Ok(OverseerValue::Null)
    }

    /// Whether reading this node's value means working something out that has not been yet.
    fn unworked(params: &crate::types::Params) -> bool {
        match params.get("value") {
            Some(OverseerValue::Formula(_)) => !params.contains_key(marks::COMPUTED_VALUE),
            Some(OverseerValue::Null) => [("fallback", marks::COMPUTED_FALLBACK), ("default", marks::COMPUTED_DEFAULT)]
                .iter()
                .any(|(declared, shadow)| {
                    matches!(params.get(declared), Some(OverseerValue::Formula(_)))
                        && !params.contains_key(shadow)
                }),
            _ => false,
        }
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
        let memo_key = if context.var_bindings.is_empty() && Self::keeps_answers(&context.reads) {
            let mut at = context.node_path.join("/");
            // A mounted node's formula is worked out at its path in its own document, which may
            // be the path of something else in the host.
            if !Self::is_the_pass_root(context.document_root, &context.reads) {
                at.insert_str(0, &format!("{:p}|", context.document_root.as_ptr()));
            }
            Some((at, formula.to_string()))
        } else {
            None
        };
        if let Some(key) = memo_key.as_ref() {
            if let Some((hit, read)) = Self::memo_lookup(&context.reads, key) {
                // The answer came from the cache, so none of the reads that produced it happen
                // again - and whatever asked for it would look as though it depends on nothing.
                // It read this formula, whose own reads are recorded under its name.
                if let Some(read) = read {
                    crate::dependencies::note_read_of_formula(read);
                }
                return Ok(hit);
            }
        }
        // Worked out under its own name, which is what whatever asked is recorded as reading.
        // Costs nothing when no graph is being recorded.
        let cuts_before = Self::circles_cut();
        let (outcome, read) = crate::dependencies::reads_while(
            // Built only when it will be used: this runs for every formula in the document on
            // every pass, and joining a path and a formula into a string each time made opening
            // the food tracker six times slower than resolving it.
            || crate::dependencies::formula_key(&context.node_path.join("/"), formula),
            || Self::evaluate_formula_uncached(formula, context),
        );
        // Not kept when a circle was cut on the way: that answer is what the formula says with
        // one of the fields it depends on standing in for itself, which is not what it says. Kept,
        // it was handed to the next evaluation of the same formula as though it were - `grams /
        // portion_weight` came out one way on a node's first round and another on its second,
        // and the value moved a pass later for no reason in the document.
        if let (Some(key), Ok(value)) = (memo_key, outcome.as_ref()) {
            if Self::circles_cut() == cuts_before {
                Self::memo_store(&context.reads, key, value.clone(), read);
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
        let Some(_in_progress) = self::pass::enter(&context.reads.under_way().formulas, &key) else {
            debug_evaluator!("[EVAL] Cycle detected for key {}, returning Null", key);
            // A circle cut, like any other - see `circles_cut`. Uncounted, the Null it stands in
            // with was kept in the memo by whatever was working it out.
            CIRCLES_CUT.with(|c| c.set(c.get() + 1));
            Self::doubt_about(|| format!("circle in formula {}", key));
            return Ok(OverseerValue::Null);
        };

        // Evaluate the parsed expression. A field may read one that reads another, down a list of
        // thousands: `evaluate_expression` sees to the stack that takes.
        // Named for the line below, which only a debugging build has.
        #[allow(clippy::let_and_return)]
        let result = Self::evaluate_expression(&expression, context);
        debug_evaluator!(
            "[EVAL] End evaluate_formula at path {:?}: result = {:?}",
            context.node_path,
            result
        );
        result
    }

    /// Evaluate a parsed FormulaExpression within the given context
    fn evaluate_expression(
        expr: &FormulaExpression,
        context: &EvaluationContext,
    ) -> Result<OverseerValue, OverseerError> {
        crate::deep::with_room(|| Self::evaluate_expression_here(expr, context))
    }

    #[allow(clippy::let_and_return, reason = "the debug-evaluator feature prints each result before it is returned")]
    fn evaluate_expression_here(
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
                    match then_branch {
                        Some(then_branch) => Self::evaluate_expression(then_branch, context),
                        None => Ok(cond_val),
                    }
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
                    if let Some((_, real)) = Self::path_in_pass(cur, &context.reads) {
                        p = real;
                    }
                    return Self::effective_value(cur, &p, context.document_root, &context.reads);
                }
                Err(OverseerError::FormulaError(
                    "Base of path does not resolve to a node".to_string(),
                ))
            }
        }
    }
}
