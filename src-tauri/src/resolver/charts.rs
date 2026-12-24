//! The series a chart draws, worked out from the entries it plots.

use crate::marks;
use crate::formula_evaluator::{EvaluationContext, Pass, Reads};
use crate::types::OverseerNode;
use super::calendar::drawn_by_style;
use super::passes::resolve_path_vec_to_node;
use super::profile::profile_enabled;
use super::windows::note_missed_under;

/// Compute chart plot series by evaluating per-item x/y expressions on a source container.
/// Work out every chart's series.
///
/// Public because a selective resolve calls it outright rather than deciding which charts are
/// affected. A chart's series hangs on its plot children while the dependency is recorded against
/// the chart, so the two do not line up - and a chart drawn from stale numbers is exactly the kind
/// of wrong nobody notices. Measured at about twenty milliseconds on the documents here, against
/// seconds for the full resolve this replaces, so the safe answer is also nearly free.
///
/// Over the document itself rather than a copy of it, the way a pass over formulas is - see
/// `recursively_evaluate_node_formulas_selective`. The copy was nearly all of what this cost, and
/// it runs on every edit.
pub fn compute_chart_series(nodes: &mut Vec<OverseerNode>) {
    let root: *mut [OverseerNode] = nodes.as_mut_slice();
    // SAFETY: `root` is the caller's document, borrowed for as long as this runs, and only this
    // thread has it. What is written is each plot's series, between one chart and the next, which
    // no boundary is made of and which moves no node.
    unsafe {
        let pass = Pass::of_the_charts(&*root);
        let first = root as *mut OverseerNode;
        let mut top = crate::addressing::Level::default();
        for i in 0..root.len() {
            let node_ptr = first.add(i);
            let (mut current_path, mut fresh) = crate::addressing::top_step(&*node_ptr, &mut top);
            let level = if crate::addressing::is_wrapper(&*node_ptr) { &mut top } else { &mut fresh };
            recursively_compute_chart_series(
                node_ptr,
                std::ptr::null(),
                &mut current_path,
                root as *const [OverseerNode],
                &pass,
                level,
            );
        }
    }
}

/// The context a plot's lambda is worked out in for one entry it draws: the chart's document,
/// at the entry's place in it.
///
/// Made outright rather than with `EvaluationContext::new_with_current_and_parent`, which works
/// out a node a mount brought in in its own file: the lambdas are the chart's formulas, not the
/// entry's, and a tracker's chart over the people it mounts reads its own `/project/History` for
/// each of them.
fn plotted_entry<'a>(
    item: &'a OverseerNode,
    list: Option<&'a OverseerNode>,
    item_path: Vec<String>,
    document_root: &'a [OverseerNode],
    reads: Reads<'a>,
) -> EvaluationContext<'a> {
    EvaluationContext {
        current_node: item,
        parent_node: list,
        document_root,
        node_path: item_path,
        var_bindings: std::collections::HashMap::new(),
        reads,
    }
}

unsafe fn recursively_compute_chart_series(
    node_ptr: *mut OverseerNode,
    _parent_ptr: *const OverseerNode,
    current_path: &mut Vec<String>,
    // The document being written: read from while a chart's series are worked out, and written
    // to once they are.
    document_root: *const [OverseerNode],
    pass: &Pass,
    // Numbers this node's children in the path - see `addressing::Level`.
    level: &mut crate::addressing::Level,
) {
    use crate::formula_evaluator::{EvaluationContext, FormulaEvaluator};
    use crate::types::OverseerValue;

    // Process chart nodes: collect bounds across plots
    if (*node_ptr).node_type == "chart" {
        // Worked out with nothing written, and written afterwards: the plot, the parameter, and
        // its JSON.
        let mut series_of: Vec<(usize, &'static str, String)> = Vec::new();
        let mut global_min_x: Option<f64> = None;
        let mut global_max_x: Option<f64> = None;
        let mut global_min_y: Option<f64> = None;
        let mut global_max_y: Option<f64> = None;
        {
            let node: &OverseerNode = &*node_ptr;
            let document_root: &[OverseerNode] = &*document_root;
            // Nothing is written until the series are, below, so a filter over a list can be
            // answered from an index of it - see `Pass::indexes_while_unchanged`.
            let _indexes = pass.indexes_while_unchanged();
            let reads = Reads::of(pass, document_root);
            // A chart's series is worked out here rather than with the formulas, so it has to say what
            // it is working out or the lists it reads are recorded against nobody - and an edit to a
            // reading would leave the graph it is drawn on showing the old one.
            let _recording = crate::dependencies::WorkingOut::value(&format!(
                "{}#_computed_series",
                current_path.join("/")
            ));
            // The kind as written, as the formula pass worked it out, or worked out here when this
            // runs before it - a kind is a parameter like any, and may be a formula. Read while
            // the series is being worked out, so what the kind reads is recorded against it.
            let per_entry_chart = {
                let params = &node.parameters;
                let kind = match params.get(marks::COMPUTED_KIND).or_else(|| params.get("kind")) {
                    Some(OverseerValue::String(k)) => Some(k.clone()),
                    Some(OverseerValue::Formula(f)) => {
                        let ctx = EvaluationContext::at_path(current_path.clone(), document_root, reads.clone());
                        match FormulaEvaluator::evaluate_formula(f, &ctx) {
                            Ok(OverseerValue::String(k)) => Some(k),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                kind.is_some_and(|k| matches!(k.to_lowercase().as_str(), "bar" | "pie" | "doughnut"))
            };

            // The document the chart's plots read, and the chart's place in it: for a chart a
            // mount brought in, its own file's frame - see `Pass::of_the_charts` - so
            // `source=$(/items/Rarities)` starts from that file's top, as a formula does, and
            // its lambdas are worked out there for each entry - see `plotted_entry`.
            let own = EvaluationContext::at_path(current_path.clone(), document_root, reads.clone());
            let (document_root, chart_path): (&[OverseerNode], &[String]) = (own.document_root, &own.node_path);

            // Iterate plot children
            for (plot_at, plot) in node.children.iter().enumerate().filter(|(_, c)| c.node_type == "plot") {
                // The series is the plot's, and what it reads is recorded against it too, as well as
                // against the chart's bounds: an edit to an entry it draws reaches the plot.
                let _plot_recording = (!plot.name.is_empty()).then(|| {
                    crate::dependencies::WorkingOut::value(&format!(
                        "{}/{}#{}",
                        current_path.join("/"),
                        plot.name,
                        marks::COMPUTED_SERIES
                    ))
                });
                // Build an evaluation context for source resolution
                let ctx = EvaluationContext::at_path(chart_path.to_vec(), document_root, reads.clone());
                let picked = |key: &str| plot.parameters.get(key).and_then(crate::entry_picker::lambda_of);

                // Over a list with parts it has not read, the points of the entries it does not
                // hold are had from the summaries of its parts, and the entries it holds are
                // drawn as any - see `FormulaEvaluator::plot_from_summaries`. Tried before the
                // source is worked out below, which would reach past what the list holds and
                // have it read whole.
                let mut from_parts: Vec<(OverseerValue, OverseerValue)> = Vec::new();
                let mut drawn_from_parts = None;
                if let (false, Some(OverseerValue::Formula(f)), Some(x), Some(y)) =
                    (per_entry_chart, plot.parameters.get("source"), picked("x"), picked("y"))
                {
                    match FormulaEvaluator::plot_from_summaries(f, &x, &y, &ctx) {
                        Some(Ok((path, held, points))) => {
                            from_parts = points;
                            drawn_from_parts = Some((path, held));
                        }
                        Some(Err((list, why))) => {
                            if profile_enabled() {
                                eprintln!("[PARTS] {} read whole: {}", list.name, why);
                            }
                            note_missed_under(list);
                        }
                        None => {}
                    }
                }

                // Resolve source: support plain path string OR a processed list via method chain
                enum SourceItems<'a> {
                    FromPath(Vec<String>, &'a OverseerNode),
                    FromList(Vec<String>, Vec<&'a OverseerNode>),
                }
                let source_items: Option<SourceItems> = match plot.parameters.get("source") {
                    _ if drawn_from_parts.is_some() => {
                        drawn_from_parts.take().map(|(path, held)| SourceItems::FromList(path, held))
                    }
                    Some(OverseerValue::String(s)) => resolve_path_from(document_root, chart_path, s)
                        .map(|(p, n)| SourceItems::FromPath(p, n)),
                    Some(OverseerValue::Formula(f)) => {
                        // Try to evaluate to a string path first
                        match FormulaEvaluator::evaluate_formula(f, &ctx) {
                            Ok(OverseerValue::String(s)) => {
                                resolve_path_from(document_root, chart_path, &s)
                                    .map(|(p, n)| SourceItems::FromPath(p, n))
                            }
                            _ => {
                                // Fall back: treat the formula as a list-source expression
                                match FormulaEvaluator::evaluate_list_source_nodes(f, &ctx) {
                                    Ok((p, items)) => Some(SourceItems::FromList(p, items)),
                                    Err(_) => None,
                                }
                            }
                        }
                    }
                    _ => None,
                };

                if let Some(source_items) = source_items {
                    // Prepare item iteration and path seeds
                    let (source_path_vec, items, source_ref_opt): (
                        Vec<String>,
                        Vec<&OverseerNode>,
                        Option<&OverseerNode>,
                    ) = match source_items {
                        SourceItems::FromPath(p, n) => {
                            (p.clone(), n.get_accessible_children(), Some(n))
                        }
                        SourceItems::FromList(p, list) => (p, list, None),
                    };

                    // A bar or a pie draws no series over an axis: a plot reading a list gives
                    // one bar or slice per entry instead, each with the figures its lambdas give
                    // for that entry - see `per_entry_figures`.
                    if per_entry_chart {
                        let figures = per_entry_figures(plot, &items, &source_path_vec, source_ref_opt, document_root, &reads);
                        series_of.push((plot_at, marks::COMPUTED_BARS, figures));
                        continue;
                    }
                    let mut series: Vec<(f64, f64)> = Vec::new();
                    let mut draw = |xv: f64, yv: f64| {
                        if xv.is_finite() && yv.is_finite() {
                            global_min_x = Some(global_min_x.map_or(xv, |m| m.min(xv)));
                            global_max_x = Some(global_max_x.map_or(xv, |m| m.max(xv)));
                            global_min_y = Some(global_min_y.map_or(yv, |m| m.min(yv)));
                            global_max_y = Some(global_max_y.map_or(yv, |m| m.max(yv)));
                            series.push((xv, yv));
                        }
                    };

                    // Fetch x/y expressions
                    let (Some(x_src), Some(y_src)) = (picked("x"), picked("y")) else {
                        continue;
                    };

                    for item in items {
                        // Build item path for context
                        let mut item_path = source_path_vec.clone();
                        item_path.push(item.name.to_string());
                        let ctx = plotted_entry(item, source_ref_opt, item_path, document_root, reads.clone());

                        let x_val = FormulaEvaluator::evaluate_lambda_on_item(&x_src, &ctx, item).ok();
                        let y_val = FormulaEvaluator::evaluate_lambda_on_item(&y_src, &ctx, item).ok();

                        if let (Some(xv), Some(yv)) = (to_f64(x_val), to_f64(y_val)) {
                            draw(xv, yv);
                        }
                    }
                    // A list's parts come after the entries it holds, as reading it whole puts
                    // them - see `parts::bring_in`.
                    for (xv, yv) in std::mem::take(&mut from_parts) {
                        if let (Some(xv), Some(yv)) = (to_f64(Some(xv)), to_f64(Some(yv))) {
                            draw(xv, yv);
                        }
                    }

                    // Stored as a JSON string, once nothing is being read.
                    series_of.push((plot_at, marks::COMPUTED_SERIES, series_to_json(&series)));
                }
            }
        }

        let node: &mut OverseerNode = &mut *node_ptr;
        for (plot_at, key, json) in series_of {
            node.children[plot_at]
                .parameters
                .insert(key.to_string(), OverseerValue::String(json));
        }
        // Store computed bounds on the chart
        if let (Some(xmin), Some(xmax), Some(ymin), Some(ymax)) =
            (global_min_x, global_max_x, global_min_y, global_max_y)
        {
            node.parameters
                .insert(marks::COMPUTED_X_MIN.to_string(), OverseerValue::Float(xmin));
            node.parameters
                .insert(marks::COMPUTED_X_MAX.to_string(), OverseerValue::Float(xmax));
            node.parameters
                .insert(marks::COMPUTED_Y_MIN.to_string(), OverseerValue::Float(ymin));
            node.parameters
                .insert(marks::COMPUTED_Y_MAX.to_string(), OverseerValue::Float(ymax));
        }
    }

    // Not into a day drawn as a square, whose charts nobody sees - see `DRAWN_BY_STYLE`.
    if drawn_by_style(&*node_ptr) {
        return;
    }
    // Recurse - a wrapper is no step of the path, see `addressing::Level`.
    for idx in 0..(*node_ptr).children.len() {
        let child_ptr: *mut OverseerNode = (*node_ptr).children.as_mut_ptr().add(idx);
        if crate::addressing::is_wrapper(&*child_ptr) {
            recursively_compute_chart_series(child_ptr, node_ptr as *const OverseerNode, current_path, document_root, pass, level);
            continue;
        }
        current_path.push(level.segment(&(*child_ptr).name));
        recursively_compute_chart_series(
            child_ptr,
            node_ptr as *const OverseerNode,
            current_path,
            document_root,
            pass,
            &mut crate::addressing::Level::default(),
        );
        current_path.pop();
    }

    // Helpers local to this function

    /// The figures of a bar or pie plot reading a list: one `{label, color, amount, limit}` per
    /// entry, in the list's order, as a JSON array.
    ///
    /// Each of the four is either a lambda, worked out on the entry, or a plain value - written,
    /// or worked out once by the formula pass into its `_computed_` shadow - that every entry
    /// shares, such as one colour or one limit for all the bars. An entry whose amount is not a
    /// number is left out; what is drawn of the rest is the page's to decide, as for a plot of
    /// its own.
    fn per_entry_figures(
        plot: &OverseerNode,
        items: &[&OverseerNode],
        source_path: &[String],
        source_ref: Option<&OverseerNode>,
        document_root: &[OverseerNode],
        reads: &Reads,
    ) -> String {
        use crate::formula_evaluator::FormulaEvaluator;
        enum Figure {
            Lambda(crate::formula_evaluator::FormulaExpression),
            Shared(Option<OverseerValue>),
        }
        let figure = |key: &str| -> Figure {
            if let Some(OverseerValue::Formula(f)) = plot.parameters.get(key) {
                if f.trim_start().starts_with('|') {
                    if let Ok(parsed) = FormulaEvaluator::parse_lambda(f) {
                        return Figure::Lambda(parsed);
                    }
                    return Figure::Shared(None);
                }
            }
            Figure::Shared(
                plot.parameters
                    .get(&marks::computed_of(key))
                    .or_else(|| plot.parameters.get(key))
                    .filter(|v| !matches!(v, OverseerValue::Formula(_)))
                    .cloned(),
            )
        };
        let (label, color, amount, limit) = (figure("label"), figure("color"), figure("amount"), figure("limit"));

        let mut entries: Vec<serde_json::Value> = Vec::new();
        for item in items {
            let mut item_path = source_path.to_vec();
            item_path.push(item.name.to_string());
            let ctx = plotted_entry(item, source_ref, item_path, document_root, reads.clone());
            let on_entry = |f: &Figure| -> Option<OverseerValue> {
                match f {
                    Figure::Lambda(expr) => FormulaEvaluator::evaluate_parsed_lambda_on_item(expr, &ctx, item).ok(),
                    Figure::Shared(v) => v.clone(),
                }
            };
            let Some(amount) = to_f64(on_entry(&amount)).filter(|a| a.is_finite()) else {
                continue;
            };
            let mut entry = serde_json::Map::new();
            entry.insert("amount".into(), serde_json::json!(amount));
            if let Some(limit) = to_f64(on_entry(&limit)).filter(|l| l.is_finite()) {
                entry.insert("limit".into(), serde_json::json!(limit));
            }
            if let Some(text) = on_entry(&label).as_ref().and_then(to_text) {
                entry.insert("label".into(), serde_json::json!(text));
            }
            if let Some(text) = on_entry(&color).as_ref().and_then(to_text) {
                entry.insert("color".into(), serde_json::json!(text));
            }
            entries.push(serde_json::Value::Object(entry));
        }
        serde_json::Value::Array(entries).to_string()
    }

    fn to_text(v: &OverseerValue) -> Option<String> {
        match v {
            OverseerValue::String(s) | OverseerValue::Date(s) | OverseerValue::Timestamp(s) => Some(s.clone()),
            OverseerValue::Integer(i) => Some(i.to_string()),
            OverseerValue::Float(f) => Some(f.to_string()),
            OverseerValue::Boolean(b) => Some(b.to_string()),
            _ => None,
        }
    }

    fn to_f64(v: Option<OverseerValue>) -> Option<f64> {
        match v? {
            OverseerValue::Integer(i) => Some(i as f64),
            OverseerValue::Float(f) => Some(f),
            // Accept numeric-looking strings directly
            OverseerValue::String(s) => {
                // Try plain number first
                if let Ok(n) = s.parse::<f64>() {
                    return Some(n);
                }
                // Try a variety of time string forms
                parse_time_string_to_epoch_ms(&s)
            }
            OverseerValue::Timestamp(ts) => {
                // Parse to epoch ms via robust parser
                parse_time_string_to_epoch_ms(&ts)
            }
            OverseerValue::Date(d) => {
                // Treat YYYY-MM-DD as midnight UTC
                let ts = format!("{}T00:00:00Z", d);
                parse_time_string_to_epoch_ms(&ts)
            }
            _ => None,
        }
    }

    // Read the way a formula reads a timestamp, so that a plot and a formula agree on what a
    // text means as an instant.
    fn parse_time_string_to_epoch_ms(s: &str) -> Option<f64> {
        FormulaEvaluator::to_utc(&OverseerValue::String(s.to_string()))
            .map(|dt| dt.timestamp_millis() as f64)
    }

    fn series_to_json(series: &[(f64, f64)]) -> String {
        let mut s = String::from("[");
        for (i, (x, y)) in series.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!("[{},{}]", x, y));
        }
        s.push(']');
        s
    }
}

/// Resolve a simple path string from the current node path to a node and return both its path vec and ref.
/// Supports:
/// - Absolute paths starting with '/': resolved from root ("/Root/Child")
/// - Relative paths with optional leading '../'
fn resolve_path_from<'a>(
    document_root: &'a [OverseerNode],
    current_path: &[String],
    path: &str,
) -> Option<(Vec<String>, &'a OverseerNode)> {
    // Build starting path
    let segments: Vec<&str> = path.split('/').collect();
    if path.starts_with('/') {
        // Absolute: first segment is empty, skip it and start from root
        if segments.len() < 2 {
            return None;
        }
        let mut out: Vec<String> = Vec::new();
        // First real segment must match a root node
        let first = segments[1];
        let root = document_root.iter().find(|n| n.name == first)?;
        out.push(first.to_string());
        let mut current = root;
        for seg in &segments[2..] {
            if seg.is_empty() {
                continue;
            }
            current = current.accessible_child(seg)?;
            out.push(seg.to_string());
        }
        Some((out, current))
    } else {
        // Relative: start from current_path, apply '../' hops, then descend
        let mut base: Vec<String> = current_path.to_vec();
        // Remove current node (we want to resolve from the chart node's parent for sibling lookup)
        if !base.is_empty() {
            base.pop();
        }
        let mut idx = 0usize;
        while idx < segments.len() && segments[idx] == ".." {
            if base.is_empty() {
                return None;
            }
            base.pop();
            idx += 1;
        }
        // Resolve base to node
        let mut current = resolve_path_vec_to_node(document_root, &base)?;
        let mut out = base;
        for seg in &segments[idx..] {
            if seg.is_empty() {
                continue;
            }
            current = current.accessible_child(seg)?;
            out.push(seg.to_string());
        }
        Some((out, current))
    }
}
