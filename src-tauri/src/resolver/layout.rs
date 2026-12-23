//! The layout a container ends up with, sizes and table columns, and what is never shown.

use crate::marks;
use crate::types::{OverseerNode, OverseerValue};

/// A node that stands for something happening rather than something on screen.
///
/// Kept in step with `isEventHandlerName` and `isActionName` in the renderer, which say the same
/// thing about the same names. A row template holds these inside a button rather than beside its
/// fields, so in practice this catches nothing - it is here so that a template written the other
/// way does not grow a column with no cells in it.
fn is_event_or_action_name(name: &str) -> bool {
    let n = name.to_lowercase();
    matches!(
        n.as_str(),
        "click" | "hold" | "change" | "dblclick"
            | "set" | "inc" | "dec" | "toggle" | "clear" | "clear_list" | "ensure_in_list"
            | "ensure" | "remove" | "append" | "move" | "sort" | "set_now" | "set_now_ts"
            | "activate" | "deactivate"
    )
}

/// Whether a node is hidden by its declaration rather than by a formula.
///
/// The distinction the whole table rests on. `hidden=true` is bookkeeping - a field that exists
/// to be read by other formulas and is never drawn - and it gets no column. `hidden=$(kids == 0)`
/// is a field that is drawn on some rows and not others, and it must get one: without a column of
/// its own the rows that lack it would slide left and stop lining up with the rows that have it.
fn is_always_hidden(node: &OverseerNode) -> bool {
    match node.parameters.get("hidden") {
        Some(OverseerValue::Boolean(b)) => *b,
        Some(OverseerValue::String(s)) => s.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

fn css_size_text(value: &OverseerValue) -> Option<String> {
    match value {
        OverseerValue::CssSize(size) => Some(size.to_string()),
        OverseerValue::String(s) if !s.is_empty() => Some(s.clone()),
        OverseerValue::Integer(i) => Some(format!("{}px", i)),
        _ => None,
    }
}

/// The columns a table draws, read off the entry template.
///
/// It has to come from the template rather than from the rows, for two reasons. A row only shows
/// the fields it currently has, and which those are differs from row to row - a leaf has no
/// percentage, a task with children has no finish button - so no single row knows the full set.
/// And a list with nothing in it has no rows at all, which is exactly when a heading is worth
/// most.
///
/// Each column carries what the renderer needs and nothing else: the field's name, to match a
/// cell to a column; its label, which becomes the heading; its width, which moves from the cell
/// to the column because a percentage on a grid item is a percentage of its own column; whether
/// it takes a line of its own below the rest; whether it is a separator; and where in its cell
/// the field says its value sits (`alignment`), which its heading follows.
///
/// A mark has no name of its own - every one is called `mark` - so two of them in a row would be
/// one column. A mark's column is named by its place among the template's marks instead,
/// `mark#0`, `mark#1`, and the page counts the marks of a row the same way. A separator is a
/// column only while it runs down the row; one laid along it (`layout="horizontal"`) rules a
/// line of its own across the row, as `span="row"` does, and its column takes no room unless it
/// asks for a width: the line it draws sits on the edge between its neighbours.
pub(super) fn table_columns(template: &OverseerNode) -> String {
    let mut columns = Vec::new();
    let mut marks = 0;
    for child in &template.children {
        if is_event_or_action_name(&child.name)
            || is_always_hidden(child)
            || crate::contexts::is_context(child)
        {
            continue;
        }
        let label = match child.parameters.get("label") {
            Some(OverseerValue::String(s)) => s.clone(),
            _ => String::new(),
        };
        let is_separator = child.node_type == "mark"
            && matches!(
                child.parameters.get("type"),
                Some(OverseerValue::String(s)) if s == "separator"
            );
        let along_the_row =
            is_separator && calculate_effective_layout(child, Some("horizontal")) == "horizontal";
        let width = child
            .parameters
            .get("width")
            .and_then(css_size_text)
            .unwrap_or_else(|| if is_separator { "0px".to_string() } else { String::new() });
        let spans_the_row = along_the_row
            || matches!(
                child.parameters.get("span"),
                Some(OverseerValue::String(s)) if s == "row"
            );
        let name = if child.node_type == "mark" {
            marks += 1;
            format!("mark#{}", marks - 1)
        } else {
            child.name.to_string()
        };
        // A node lifted with `on-top` lies over the row rather than in a column of it.
        if matches!(crate::spellings::param(&child.parameters, "on-top", &["on_top"]), Some(OverseerValue::Boolean(true))) {
            continue;
        }
        // Where a field says its value sits, its heading sits too, so the two line up.
        let align = match child.parameters.get("alignment") {
            Some(OverseerValue::String(s)) if child.node_type != "mark" => s.clone(),
            _ => String::new(),
        };
        columns.push(serde_json::json!({
            "name": name,
            "label": label,
            "width": width,
            "span": spans_the_row,
            "separator": is_separator,
            "align": align,
        }));
    }
    serde_json::to_string(&columns).unwrap_or_else(|_| "[]".to_string())
}

/// Resolves layout parameters for all nodes, calculating effective layout based on parent and parameter values
/// Lay out the node at these indices, and everything in it, as a whole pass would.
///
/// What it inherits is the layout of the nearest container above it, whose own was settled when
/// the document was laid out. Followed by indices rather than names, since a div without a name is
/// no step of an address and still a container whose layout its children inherit.
pub(super) fn lay_out_within(nodes: &mut [OverseerNode], at: &[usize]) {
    let Some((&last, above)) = at.split_last() else { return };
    let mut parent_layout: Option<String> = None;
    let mut level = nodes;
    for &index in above {
        let Some(node) = level.get_mut(index) else { return };
        if lays_out(node) {
            if let Some(OverseerValue::String(layout)) = node.parameters.get(marks::EFFECTIVE_LAYOUT) {
                parent_layout = Some(layout.clone());
            }
        }
        level = &mut node.children;
    }
    let Some(node) = level.get_mut(last) else { return };
    resolve_layout_parameters(std::slice::from_mut(node), parent_layout.as_deref());
}

/// Containers support layout. Template instances count as containers when their _original_type
/// is div/list.
fn lays_out(node: &OverseerNode) -> bool {
    node.node_type == "div"
        || node.node_type == "list"
        || matches!(node.parameters.get(marks::ORIGINAL_TYPE), Some(OverseerValue::String(t)) if t == "div" || t == "list")
}

pub(super) fn resolve_layout_parameters(nodes: &mut [OverseerNode], parent_layout: Option<&str>) {
    for node in nodes.iter_mut() {
        if lays_out(node) {
            let effective_layout = calculate_effective_layout(node, parent_layout);

            // Store the calculated layout in parameters for the renderer to use
            node.parameters.insert(
                marks::EFFECTIVE_LAYOUT.to_string(),
                OverseerValue::String(effective_layout.clone()),
            );

            // Optional alignment across the secondary axis: near|center|far
            if let Some(OverseerValue::String(align)) = node.parameters.get("alignment") {
                let a = match align.as_str() {
                    "near" | "center" | "far" => align.clone(),
                    _ => "near".to_string(),
                };
                node.parameters
                    .insert(marks::EFFECTIVE_ALIGNMENT.to_string(), OverseerValue::String(a));
            }
            debug_resolver!(
                "[RESOLVER] Node {} effective layout: {}",
                node.name,
                effective_layout
            );

            // Recursively resolve children with this node's effective layout
            if !node.children.is_empty() {
                resolve_layout_parameters(&mut node.children, Some(&effective_layout));
            }
        } else {
            // A field is not a container, but it does arrange two things: its label and its
            // value. That arrangement alternates with the nesting exactly as a div's does -
            // label above the value inside a horizontal row, beside it inside a vertical
            // column - so it is the same calculation, and `layout` on the field overrides it
            // with the same vocabulary: horizontal, vertical, inherit, opposite.
            //
            // Under its own key rather than `_effective_layout`, and the children still
            // inherit the *parent's* layout rather than this one. A field is not a layout
            // parent for whatever is nested under it - a handler, an override - and making it
            // one would flip the arrangement of anything below without being asked to.
            //
            // Kept only when the label goes beside the value. Above it is what the page does when
            // the key is absent, and it was on nearly every field of every document - 8,600 on the
            // food tracker - to say the default.
            if calculate_effective_layout(node, parent_layout) == "horizontal" {
                node.parameters.insert(
                    marks::LABEL_LAYOUT.to_string(),
                    OverseerValue::String("horizontal".to_string()),
                );
            } else {
                node.parameters.remove(marks::LABEL_LAYOUT);
            }

            // For non-container nodes, just pass through the parent layout to children
            if !node.children.is_empty() {
                resolve_layout_parameters(&mut node.children, parent_layout);
            }
        }
    }
}

/// Calculate the effective layout for a node based on its layout parameter and parent layout
fn calculate_effective_layout(node: &OverseerNode, parent_layout: Option<&str>) -> String {
    // Check if node has explicit layout parameter
    if let Some(OverseerValue::String(layout_value)) = node.parameters.get("layout") {
        match layout_value.as_str() {
            "vertical" => return "vertical".to_string(),
            "horizontal" => return "horizontal".to_string(),
            // Along the row and on to the next when the row runs out. Unlike `horizontal`,
            // which wraps whatever widths its children happen to have, this fits as many
            // equal columns as there is room for - so a list of cards is three across on a
            // wide window and one on a narrow one, without the document naming a width.
            "flow" => return "flow".to_string(),
            "inherit" => {
                return parent_layout.unwrap_or("vertical").to_string();
            }
            "opposite" => {
                return match parent_layout.unwrap_or("vertical") {
                    "vertical" => "horizontal".to_string(),
                    "horizontal" => "vertical".to_string(),
                    _ => "horizontal".to_string(), // Default opposite of vertical
                };
            }
            _ => {
                debug_resolver!(
                    "[RESOLVER] Unknown layout value: {}, defaulting to opposite",
                    layout_value
                );
            }
        }
    }

    // Default behavior: opposite to parent (or horizontal if no parent)
    match parent_layout.unwrap_or("vertical") {
        "vertical" => "horizontal".to_string(),
        "horizontal" => "vertical".to_string(),
        _ => "horizontal".to_string(),
    }
}
