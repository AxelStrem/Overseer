//! The cells of a grid.

use crate::marks;
use crate::types::{OverseerNode, OverseerValue};
use super::GRID_MADE;
use super::merge::merge_node;
use super::room;
use super::templates::{as_a_template, find_template_or_why, mark_as_template_copy, style_of};

/// The most cells a grid or an array has. Every cell is made when the document is opened, so a
/// size with a digit too many would take the memory of the whole server.
const MOST_CELLS: usize = 10_000;

/// A grid's size, `columns` by `rows`, when both are whole numbers above 0 and it has no more
/// than `MOST_CELLS`. An array is a grid of one row, `length` long.
pub fn grid_size(node: &OverseerNode) -> Option<(usize, usize)> {
    written_size(node).filter(|(columns, rows)| {
        columns.checked_mul(*rows).is_some_and(|cells| cells <= MOST_CELLS)
    })
}

/// A grid's size as it is written, however large.
fn written_size(node: &OverseerNode) -> Option<(usize, usize)> {
    let size = |key: &str| match node.parameters.get(key) {
        Some(OverseerValue::Integer(n)) if *n > 0 => Some(*n as usize),
        _ => None,
    };
    if node.node_type == "array" {
        return Some((size("length")?, 1));
    }
    Some((size("columns")?, size("rows")?))
}

/// The value a field of a plain type holds before anything is written to it.
fn empty_value_of(type_name: &str) -> OverseerValue {
    match type_name {
        "int" => OverseerValue::Integer(0),
        "float" => OverseerValue::Float(0.0),
        "bool" | "checkbox" => OverseerValue::Boolean(false),
        _ => OverseerValue::String(String::new()),
    }
}

/// Fills a grid with its cells: `columns` x `rows` copies of its `entry=`, named `A1`, `B1`, ...
/// row by row, with what the grid's block writes matched onto them by name, as an instance's
/// block is matched onto its template. So a grid is an instance of a template made of its cells:
/// only what the block wrote is saved, and a cell set since is written into the block as
/// `- C5 { ... }`, as an instance's inherited field is.
///
/// An array is made the same way, as one row: its elements are named by the column letters
/// alone, `A`, `B`, ...
///
/// Returns whether it made them. A template not there yet is waited for, as a list waits.
pub(super) fn make_grid_cells(
    node: &mut OverseerNode,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> bool {
    if node.parameters.contains_key(GRID_MADE) {
        return false;
    }
    let refuse = |node: &mut OverseerNode, why: String| {
        node.parameters
            .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
        node.parameters
            .insert(GRID_MADE.to_string(), OverseerValue::Boolean(true));
        true
    };
    let kind = node.node_type.clone();
    let array = kind == "array";
    let Some((columns, rows)) = grid_size(node) else {
        let why = if written_size(node).is_some() {
            let cells = if array { "elements" } else { "cells" };
            format!("{} '{}' has more than {} {}", kind, node.name, MOST_CELLS, cells)
        } else if array {
            format!("array '{}' needs length=, a whole number above 0", node.name)
        } else {
            format!("grid '{}' needs columns= and rows=, each a whole number above 0", node.name)
        };
        return refuse(node, why);
    };
    let cell = match cell_of_entry(node, all_nodes, missed) {
        Err(why) => return refuse(node, why),
        Ok(None) => return false,
        Ok(Some(cell)) => cell_made_ready(node, &cell),
    };
    if let Err(why) = room::take(columns * rows, &cell, &format!("{} '{}'", kind, node.name)) {
        return refuse(node, why);
    }
    let mut cells = Vec::with_capacity(columns * rows);
    for row in 0..rows {
        for column in 0..columns {
            let name = if array {
                crate::addressing::element_name(column)
            } else {
                crate::addressing::cell_name(column, row)
            };
            cells.push(named(&cell, name));
        }
    }

    let written = std::mem::take(&mut node.children);
    let outside: Vec<&str> = written
        .iter()
        .map(|w| w.name.as_str())
        .filter(|name| {
            !crate::addressing::place_in(&kind, name)
                .is_some_and(|(column, row)| column < columns && row < rows)
        })
        .collect();
    if !outside.is_empty() {
        let why = if array {
            format!(
                "array '{}' is {} long, and has no element {}",
                node.name,
                columns,
                outside.join(", ")
            )
        } else {
            format!(
                "grid '{}' is {} by {}, and has no cell {}",
                node.name,
                columns,
                rows,
                outside.join(", ")
            )
        };
        node.parameters
            .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
    }
    node.children = cells;
    node.parameters
        .insert(marks::FROM_TEMPLATE.to_string(), OverseerValue::Boolean(true));
    node.parameters
        .insert(GRID_MADE.to_string(), OverseerValue::Boolean(true));
    if !written.is_empty() {
        let names: Vec<String> = written.iter().map(|w| w.name.to_string()).collect();
        node.parameters.insert(
            marks::EXPLICIT_OVERRIDES.to_string(),
            OverseerValue::String(names.join(",")),
        );
        merge_node(node, &written, all_nodes);
    }
    true
}

/// What every cell of a grid, an array or a calendar is made from: a copy of its `entry=`, a
/// template or a field type. `Ok(None)` while the template is not there yet, which is waited for
/// as a list waits; `Err` says why there is nothing to make cells from.
pub(super) fn cell_of_entry(
    node: &OverseerNode,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> Result<Option<OverseerNode>, String> {
    match node.parameters.get("entry").cloned() {
        Some(OverseerValue::Template(path)) => match find_template_or_why(all_nodes, &path)? {
            None => {
                if crate::bases::reference(&path).file.is_none() {
                    missed.push(crate::bases::reference(&path).name.clone());
                }
                Ok(None)
            }
            Some(found) => {
                let template = as_a_template(found, &path, all_nodes, missed);
                let mut cell = template.clone();
                cell.adopt_template_snapshot(&template);
                cell.node_type = crate::types::Name::new(&template.name);
                cell.parameters.insert(
                    marks::ORIGINAL_TYPE.to_string(),
                    OverseerValue::String(template.node_type.to_string()),
                );
                Ok(Some(cell))
            }
        },
        Some(OverseerValue::String(type_name)) if crate::bases::is_type(&type_name) => {
            let mut cell = OverseerNode::new_with_type(type_name.clone(), None);
            cell.parameters
                .insert("value".to_string(), empty_value_of(&type_name));
            Ok(Some(cell))
        }
        _ => Err(format!(
            "{} '{}' needs entry=, a template or a field type",
            node.node_type, node.name
        )),
    }
}

/// One cell of `node`, named `name`, made from `cell` as `cell_of_entry` gave it: something the
/// template gave, and so not saved until something is set in it.
pub(super) fn one_cell(node: &OverseerNode, cell: &OverseerNode, name: String) -> OverseerNode {
    named(&cell_made_ready(node, cell), name)
}

/// A copy of a cell made ready by `cell_made_ready`, named `name`.
pub(super) fn named(ready: &OverseerNode, name: String) -> OverseerNode {
    let mut one = ready.clone();
    one.name = name.into();
    one
}

/// A cell of `node` as `one_cell` makes it, but for its name - made once for all the cells of a
/// grid or a calendar, each then a copy of it, rather than marked through again for each: a year
/// of days cost a walk of the whole template per day.
pub(super) fn cell_made_ready(node: &OverseerNode, cell: &OverseerNode) -> OverseerNode {
    let (indent_unit, newline) = style_of(node);
    let mut one = cell.clone();
    one.is_hierarchy_transparent = false;
    mark_as_template_copy(&mut one);
    if one.source_snapshot.is_none() {
        one.synthesize_snapshot_with_style_recursive(indent_unit, newline);
    }
    one
}
