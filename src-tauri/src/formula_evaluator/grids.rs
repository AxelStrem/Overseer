//! Picks from a grid, an array and a calendar.

use crate::types::{OverseerError, OverseerNode, OverseerValue};
use super::{EvaluationContext, FormulaEvaluator, FormulaExpression, MethodCall};

impl FormulaEvaluator {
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
    pub(super) fn one_cell_of_a_grid<'a>(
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
        match (Self::path_in_pass(grid, &context.reads), Self::path_in_pass(cell, &context.reads)) {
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
        let root = Self::document_of(calendar, root, &context.reads);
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
                if let Some(cell) = Self::calendar_day(calendar, day) {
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

    /// A calendar's own cell for a day, if it has one. Its days are kept in date order, with
    /// anything that is no day after them (see `resolver::make_calendar_cells`, and
    /// `resolver::add_calendar_day` for a day put in later), so the day is found by halving
    /// rather than by reading every cell: a chart over a year of days reads thousands of them.
    fn calendar_day(calendar: &OverseerNode, day: chrono::NaiveDate) -> Option<&OverseerNode> {
        let found = calendar
            .children
            .binary_search_by(|c| match crate::addressing::date_of(&c.name) {
                Some(other) => other.cmp(&day),
                None => std::cmp::Ordering::Greater,
            })
            .ok()
            .map(|at| &calendar.children[at]);
        debug_assert!(
            found.is_some() || !calendar.children.iter().any(|c| crate::addressing::date_of(&c.name) == Some(day)),
            "the days of calendar '{}' are out of date order",
            calendar.name
        );
        found
    }

    /// What `Days.at(date)` reads as for a day with no cell, in a calendar of a field type: the
    /// type's empty value, which is what the cell would hold. `None` for anything else.
    pub(super) fn calendar_day_left_empty(
        calendar: Option<&OverseerNode>,
        call: &MethodCall,
        context: &EvaluationContext,
    ) -> Option<OverseerValue> {
        let calendar = calendar.filter(|c| c.node_type == "calendar" && call.name == "at")?;
        // A view's days are the calendar's it shows.
        let calendar = match calendar.parameters.get(crate::resolver::VIEW_OF) {
            Some(OverseerValue::String(of)) => {
                crate::addressing::find(Self::document_of(calendar, context.document_root, &context.reads), of)?
            },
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
    pub(super) fn grid_pick<'a>(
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
}
