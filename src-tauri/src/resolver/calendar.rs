//! Calendars: the days one shows, the views of it, and the entries that fall on its days.

use crate::marks;
use crate::types::{OverseerNode, OverseerValue};
use super::{
    hold_numbers_as_declared, BROUGHT_IN_WITH, CALENDAR_RANGE, DRAWN_BY_STYLE, EVENTS_OF,
    EVENTS_PROBLEM, GRID_MADE, IN_VIEW, IN_VIEW_OF, NOT_WORKED_OUT, READS_NOTED, VIEW_AT, VIEW_OF,
    VIEW_PARAMETER,
};
use super::grid::{cell_made_ready, cell_of_entry, named, one_cell};
use super::layout::lay_out_within;
use super::merge::{mark_written, merge_into_field, merge_node, written_here};
use super::profile::profile_enabled;
use super::reach::{is_held, note_reads_of};
use super::room;
use super::templates::{holds_mount, resolve_node_templates, WALKED, WORKING_OUT};
use super::windows::{days_wanted_of, not_worked_out, paths_within};

/// Whether this is a day drawn by its style alone - see `DRAWN_BY_STYLE`.
pub fn drawn_by_style(node: &OverseerNode) -> bool {
    matches!(node.parameters.get(DRAWN_BY_STYLE), Some(OverseerValue::Boolean(true)))
}

/// Sets the lists of a day drawn as a square aside as written, `day` being its calendar's address
/// and its own name - or, without one, takes them back for making as any other day's.
///
/// A square is coloured by a few fields of its day, and a day's lists - the meals of a food
/// tracker - were most of what making a year of squares cost: an entry made from its template for
/// each, and a document grown by all of them to be kept and sent. A list set aside is left as the
/// day wrote it, as a day out of view is, and walked past by everything that walks the document. A
/// read going into one brings the day in, and the document is worked out again with the day made
/// whole - see `note_reached`; one by address, from the server, wants the day, and so never finds
/// it a square.
fn set_lists_aside(children: &mut [OverseerNode], day: Option<(&str, &str)>) {
    for child in children.iter_mut() {
        if child.node_type == "list" {
            match day {
                Some((calendar, name)) => {
                    child
                        .parameters
                        .insert(NOT_WORKED_OUT.to_string(), OverseerValue::String(calendar.to_string()));
                    child
                        .parameters
                        .insert(BROUGHT_IN_WITH.to_string(), OverseerValue::String(name.to_string()));
                }
                None => {
                    if child.parameters.remove(BROUGHT_IN_WITH).is_some() {
                        child.parameters.remove(NOT_WORKED_OUT);
                    }
                }
            }
        } else {
            set_lists_aside(&mut child.children, day);
        }
    }
}

/// Whether a calendar draws its days as a year, each a square of its style.
fn draws_a_year(calendar: &OverseerNode) -> bool {
    matches!(calendar_param(calendar, "view", "layout"), Some(OverseerValue::String(s)) if s.trim().eq_ignore_ascii_case("year"))
}

/// What a calendar writes under its parameter's name, or else under the old one it is still read
/// by (see `spellings.rs`).
pub fn calendar_param<'a>(calendar: &'a OverseerNode, name: &str, old: &str) -> Option<&'a OverseerValue> {
    calendar.parameters.get(name).or_else(|| calendar.parameters.get(old))
}

/// The most days a calendar shows at once: ten years. A range wider than that is a mistake, and
/// would make a cell for every one of its days.
const LONGEST_RANGE: i64 = 3660;

/// The date a parameter of a calendar holds - written, or worked out at the calendar's place.
fn calendar_date(
    node: &OverseerNode,
    key: &str,
    path: &[String],
    root: &[OverseerNode],
) -> Result<Option<chrono::NaiveDate>, String> {
    let Some(value) = node.parameters.get(key) else { return Ok(None) };
    let value = match value {
        OverseerValue::Formula(formula) => {
            let context = crate::formula_evaluator::EvaluationContext::new_with_current(node, path.to_vec(), root);
            crate::formula_evaluator::FormulaEvaluator::evaluate_formula(formula, &context)
                .map_err(|_| format!("calendar '{}': {}= could not be worked out", node.name, key))?
        }
        other => other.clone(),
    };
    let text = match &value {
        OverseerValue::Date(s) | OverseerValue::Timestamp(s) | OverseerValue::String(s) => s.trim().to_string(),
        _ => String::new(),
    };
    text.get(..10)
        .and_then(crate::addressing::date_of)
        .map(Some)
        .ok_or_else(|| format!("calendar '{}': {}= is not a date", node.name, key))
}

/// The day a calendar's weeks start on, as the nearest `week_start` says it, counted from Monday.
///
/// Read as a formula reading the name would, at the calendar's place: a document's own
/// `context week_start` on the way up is met there. The calendar is made while its template is
/// copied, before the copies of the contexts are put in, so where nothing on the way up says it
/// the environment's is taken - the settings', settled, else the day the page reported.
fn calendar_week_start(node: &OverseerNode, path: &[String], root: &[OverseerNode]) -> Result<u32, String> {
    let context = crate::formula_evaluator::EvaluationContext::new_with_current(node, path.to_vec(), root);
    let said = match crate::formula_evaluator::FormulaEvaluator::evaluate_formula(crate::environment::WEEK_START, &context) {
        Ok(OverseerValue::String(said)) if said == crate::environment::SYSTEM => crate::environment::first_weekday().to_string(),
        Ok(OverseerValue::String(said)) => said,
        _ => crate::environment::week_start(),
    };
    crate::environment::a_day(&said)
        .and_then(|day| crate::environment::DAYS.iter().position(|d| *d == day))
        .map(|at| at as u32)
        .ok_or_else(|| format!("calendar '{}': week_start is a day of the week, not '{}'", node.name, said))
}

/// The first and the last day a calendar shows: `from=` and `to=`, or the `period=` - a `day`, a
/// `week` from the `week_start` (see `calendar_week_start`), a `month` or a `year` - that holds
/// `at=`, today when it says nothing.
/// `from=` and `to=` each win over what the period would give.
pub fn calendar_range(
    node: &OverseerNode,
    path: &[String],
    root: &[OverseerNode],
) -> Result<(chrono::NaiveDate, chrono::NaiveDate), String> {
    use chrono::Datelike;
    let from = calendar_date(node, "from", path, root)?;
    let to = calendar_date(node, "to", path, root)?;
    let span = match calendar_param(node, "period", "span") {
        Some(OverseerValue::String(s)) => Some(s.trim().to_string()),
        Some(_) => return Err(format!("calendar '{}': period= is day, week, month or year", node.name)),
        None => None,
    };
    let spanned = match span.as_deref() {
        None => None,
        Some(span) => {
            let at = match calendar_date(node, "at", path, root)? {
                Some(at) => at,
                None => crate::formula_evaluator::FormulaEvaluator::pinned_now()
                    .with_timezone(&chrono::Local)
                    .date_naive(),
            };
            let first = match span {
                "day" => at,
                "week" => {
                    let start = calendar_week_start(node, path, root)?;
                    let back = (at.weekday().num_days_from_monday() + 7 - start) % 7;
                    at - chrono::Duration::days(back as i64)
                }
                "month" => at.with_day(1).expect("every month has a first"),
                "year" => chrono::NaiveDate::from_ymd_opt(at.year(), 1, 1).expect("every year has a first"),
                other => {
                    return Err(format!(
                        "calendar '{}': period= is day, week, month or year, not {}",
                        node.name, other
                    ))
                }
            };
            let last = match span {
                "day" => at,
                "week" => first + chrono::Duration::days(6),
                "month" => {
                    let (year, month) = if at.month() == 12 { (at.year() + 1, 1) } else { (at.year(), at.month() + 1) };
                    chrono::NaiveDate::from_ymd_opt(year, month, 1).expect("a month") - chrono::Duration::days(1)
                }
                _ => chrono::NaiveDate::from_ymd_opt(at.year(), 12, 31).expect("every year has a last"),
            };
            Some((first, last))
        }
    };
    let (from, to) = match (from, to, spanned) {
        (Some(from), Some(to), _) => (from, to),
        (from, to, Some((first, last))) => (from.unwrap_or(first), to.unwrap_or(last)),
        _ => {
            return Err(format!(
                "calendar '{}' needs from= and to=, or period=",
                node.name
            ))
        }
    };
    if to < from {
        return Err(format!("calendar '{}': to= is before from=", node.name));
    }
    if (to - from).num_days() >= LONGEST_RANGE {
        return Err(format!(
            "calendar '{}' shows more than {} days",
            node.name, LONGEST_RANGE
        ));
    }
    Ok((from, to))
}

/// The range as `CALENDAR_RANGE` holds it.
fn said_range(range: &Result<(chrono::NaiveDate, chrono::NaiveDate), String>) -> String {
    match range {
        Ok((from, to)) => format!("{}..{}", from, to),
        Err(why) => why.clone(),
    }
}

/// The address `of=` names, from the view at `address` - see `named_address`.
fn view_target_address(view: &OverseerNode, address: &str, root: &[OverseerNode]) -> Option<String> {
    named_address(view, "of", address, root)
}

/// The address a parameter of the node at `address` names - a calendar's `of=` or `events=`:
/// `../Days` from the node's place, as a formula's path steps over named nodes only; `/log/Days`
/// from the nearest ancestor holding `log`; a bare `Days` on the node and then up through its
/// ancestors. Nothing for an address no node is at.
fn named_address(node: &OverseerNode, parameter: &str, address: &str, root: &[OverseerNode]) -> Option<String> {
    let said = match node.parameters.get(parameter) {
        Some(OverseerValue::String(s)) => s.trim().to_string(),
        _ => return None,
    };
    let at: Vec<&str> = address.split('/').filter(|s| !s.is_empty()).collect();
    let exists = |candidate: &str| crate::addressing::find(root, candidate).is_some();
    let joined = |prefix: &[&str], rest: &str| {
        if prefix.is_empty() { rest.to_string() } else { format!("{}/{}", prefix.join("/"), rest) }
    };
    if let Some(anchored) = said.strip_prefix('/') {
        let first = anchored.split('/').next().unwrap_or("");
        return (0..at.len())
            .rev()
            .map(|end| (joined(&at[..end], first), joined(&at[..end], anchored)))
            .find(|(holder, _)| exists(holder))
            .map(|(_, target)| target)
            .filter(|target| exists(target));
    }
    if said.starts_with("..") || said.starts_with("./") || said == "." {
        let mut steps: Vec<&str> = at.clone();
        for step in said.split('/').filter(|s| !s.is_empty()) {
            match step {
                "." => {}
                ".." => {
                    steps.pop()?;
                }
                other => steps.push(other),
            }
        }
        let target = steps.join("/");
        return exists(&target).then_some(target);
    }
    (0..=at.len())
        .rev()
        .map(|end| joined(&at[..end], &said))
        .find(|target| exists(target))
}

/// Whether anything in the document is a view, asked before walking it with addresses.
fn holds_a_view(nodes: &[OverseerNode]) -> bool {
    nodes
        .iter()
        .any(|n| (n.node_type == "calendar" && n.parameters.contains_key("of")) || holds_a_view(&n.children))
}

/// Marks each calendar with `events=` with the address of the list it names, `_events_of`, for
/// the page to draw that list's entries over the days, or says why it cannot: the name is no list,
/// or neither the calendar nor the list says `start=`. Worked out with the document's shape, as
/// the addresses are; the page reads the entries' days itself.
pub fn mark_calendar_events(nodes: &mut [OverseerNode]) {
    fn holds_events(nodes: &[OverseerNode]) -> bool {
        nodes
            .iter()
            .any(|n| (n.node_type == "calendar" && n.parameters.contains_key("events")) || holds_events(&n.children))
    }
    if !holds_events(nodes) {
        return;
    }
    // Found by address over the tree as it stands, then put on each calendar by which node it is:
    // the walk reads the tree, and nothing changes it in between.
    let mut found: std::collections::HashMap<*const OverseerNode, Result<String, String>> = std::collections::HashMap::new();
    crate::addressing::walk(nodes, &mut |address, node| {
        if node.node_type != "calendar" || !node.parameters.contains_key("events") {
            return;
        }
        let target = named_address(node, "events", address, nodes);
        let list = target.as_deref().and_then(|at| crate::addressing::find(nodes, at)).filter(|t| t.node_type == "list");
        let said_start = |n: &OverseerNode| matches!(n.parameters.get("start"), Some(OverseerValue::String(s)) if !s.trim().is_empty());
        let result = match (list, target) {
            (Some(list), Some(at)) if said_start(node) || said_start(list) => Ok(at),
            (Some(_), _) => Err(format!("calendar '{}': events= needs start= on the calendar or the list", node.name)),
            _ => Err(format!("calendar '{}': events= names no list", node.name)),
        };
        found.insert(node as *const OverseerNode, result);
    });
    fn put(nodes: &mut [OverseerNode], found: &std::collections::HashMap<*const OverseerNode, Result<String, String>>) {
        for node in nodes.iter_mut() {
            if node.node_type == "calendar" {
                match found.get(&(node as *const OverseerNode)) {
                    Some(Ok(at)) => {
                        node.parameters.insert(EVENTS_OF.to_string(), OverseerValue::String(at.clone()));
                        node.parameters.remove(EVENTS_PROBLEM);
                    }
                    Some(Err(why)) => {
                        node.parameters.remove(EVENTS_OF);
                        node.parameters.insert(EVENTS_PROBLEM.to_string(), OverseerValue::String(why.clone()));
                    }
                    None => {
                        node.parameters.remove(EVENTS_OF);
                        node.parameters.remove(EVENTS_PROBLEM);
                    }
                }
            }
            put(&mut node.children, found);
        }
    }
    put(nodes, &found);
}

/// The views of the calendar at `target`, each with its address.
fn views_of<'a>(target: &str, root: &'a [OverseerNode]) -> Vec<(String, &'a OverseerNode)> {
    if !holds_a_view(root) {
        return Vec::new();
    }
    let mut views = Vec::new();
    // Into only what holds a view: asked of a calendar every time a write is settled, and naming
    // every node of a food tracker to find its three views was a third of a second.
    crate::addressing::walk_into(root, &|_, node| holds_a_view(&node.children), &mut |address, node| {
        if node.node_type == "calendar"
            && node.parameters.contains_key("of")
            && !not_worked_out(node)
            && view_target_address(node, address, root).as_deref() == Some(target)
        {
            views.push((address.to_string(), node));
        }
    });
    views
}

/// A view's range, worked out at its own place.
fn view_range(
    view: &OverseerNode,
    address: &str,
    root: &[OverseerNode],
) -> Result<(chrono::NaiveDate, chrono::NaiveDate), String> {
    let path = crate::addressing::name_path(root, address)
        .unwrap_or_else(|| address.split('/').map(str::to_string).collect());
    calendar_range(view, &path, root)
}

/// What `CALENDAR_RANGE` holds for a calendar: its range, and the range of each of its views, which
/// it makes cells for too - so a view's range moving makes the calendar it shows again.
fn calendar_said(node: &OverseerNode, address: &str, path: &[String], root: &[OverseerNode]) -> String {
    let mut said = said_range(&calendar_range(node, path, root));
    if !node.parameters.contains_key("of") {
        for (view_address, view) in views_of(address, root) {
            said.push_str(&format!("; {}={}", view_address, said_range(&view_range(view, &view_address, root))));
        }
    }
    said
}

/// The parameters a view's own `entry=` gives the days it shows, over those of the template the
/// calendar's days are made from: the view's `entry=` is a template made from that one, and only
/// what it sets differently is read - `<Day> HeatDay (background-color=$(...))` colours the days
/// of one view alone. Nothing for a view that names no `entry=`. A template not made from the
/// calendar's, or one adding fields of its own, is said as a problem on the view. The contexts it
/// declares are no fields: they are drawn on the days of that view alone - see `contexts`.
fn view_parameters(
    view: &OverseerNode,
    target: &OverseerNode,
    root: &[OverseerNode],
) -> Result<Vec<(crate::types::Name, OverseerValue)>, String> {
    let Some((own, days)) = view_template(view, target, root)? else { return Ok(Vec::new()) };
    let mut given: Vec<(crate::types::Name, OverseerValue)> = own
        .parameters
        .iter()
        .filter(|(key, value)| {
            !key.starts_with('_') && key.as_str() != "value" && days.parameters.get(key.as_str()) != Some(*value)
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    given.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(given)
}

/// A view's own `entry=` template and the one the days of the calendar it shows are made from,
/// for what the view gives its days over theirs - see `view_parameters`. Nothing for a view that
/// names no `entry=`, or names the days' own.
pub fn view_template(
    view: &OverseerNode,
    target: &OverseerNode,
    root: &[OverseerNode],
) -> Result<Option<(OverseerNode, OverseerNode)>, String> {
    let Some(entry) = view.parameters.get("entry") else { return Ok(None) };
    let not_made_from = || {
        format!(
            "calendar '{}': its entry= is to be a template made from the entry= of '{}'",
            view.name, target.name
        )
    };
    let (OverseerValue::Template(own_path), Some(OverseerValue::Template(days_path))) = (entry, target.parameters.get("entry")) else {
        return Err(not_made_from());
    };
    let days_name = crate::bases::reference(days_path).name;
    if crate::bases::short(own_path) == crate::bases::short(days_path) {
        return Ok(None);
    }
    let own = crate::bases::find_or_why(root, own_path)?.ok_or_else(not_made_from)?;
    let days = crate::bases::find_or_why(root, days_path)?.ok_or_else(not_made_from)?;
    // Up its chain of templates, as written or as made: a template made from another names it,
    // and once copied is typed by it.
    let mut base = own.clone();
    let mut made_from = false;
    for _ in 0..16 {
        let next = match base.template() {
            Some(path) => crate::bases::reference(path).name,
            None if base.parameters.contains_key(marks::ORIGINAL_TYPE) => base.node_type.to_string(),
            None => break,
        };
        if next == days_name {
            made_from = true;
            break;
        }
        match crate::bases::find_or_why(root, &next).ok().flatten() {
            Some(found) => base = found,
            None => break,
        }
    }
    if !made_from {
        return Err(not_made_from());
    }
    let fields: std::collections::HashSet<&str> = days.children.iter().map(|c| c.name.as_str()).collect();
    let added: Vec<&str> = own
        .children
        .iter()
        .filter(|c| !crate::contexts::is_context(c))
        .map(|c| c.name.as_str())
        .filter(|name| !name.is_empty() && !fields.contains(name))
        .collect();
    if !added.is_empty() {
        return Err(format!(
            "calendar '{}': its entry= styles the days of '{}' and adds no fields, not {}",
            view.name,
            target.name,
            added.join(", ")
        ));
    }
    Ok(Some((own, days)))
}

/// Settles a view - a calendar with `of=` - which holds no cells: the calendar it shows makes
/// them, for its own range and every view's, and marks each with the views it is in view for -
/// see `make_calendar_cells`. Here the view's own range is worked out, and what is wrong with
/// it said: an `of=` that names no calendar, or names another view; days written in its own
/// block; an `entry=` that is no template made from the days'.
///
/// Returns whether it changed anything.
fn make_calendar_view(node: &mut OverseerNode, address: &str, path: &[String], all_nodes: &[OverseerNode]) -> bool {
    let range = calendar_range(node, path, all_nodes);
    let said = said_range(&range);
    let target_address = view_target_address(node, address, all_nodes);
    let target = target_address
        .as_deref()
        .and_then(|at| crate::addressing::find(all_nodes, at))
        .filter(|t| t.node_type == "calendar");
    // One that found none last time looks again once there is one: a view and its calendar inherited
    // together are met before the calendar is made, and a range that never moves, `today()`'s,
    // left the view saying that it names none.
    let shows_days = target.is_some_and(|target| !target.parameters.contains_key("of"));
    if node.parameters.contains_key(GRID_MADE)
        && matches!(node.parameters.get(CALENDAR_RANGE), Some(OverseerValue::String(s)) if *s == said)
        && (node.parameters.contains_key(VIEW_OF) || !shows_days)
    {
        return false;
    }
    let mut problems = Vec::new();
    if let Err(why) = &range {
        problems.push(why.clone());
    }
    match target {
        None => problems.push(format!("calendar '{}': of= names no calendar", node.name)),
        Some(target) if target.parameters.contains_key("of") => problems.push(format!(
            "calendar '{}' shows '{}', which shows another calendar's days itself",
            node.name, target.name
        )),
        Some(target) => {
            if let Err(why) = view_parameters(node, target, all_nodes) {
                problems.push(why);
            }
        }
    }
    if !node.children.is_empty() {
        problems.push(format!(
            "calendar '{}' shows the days of another and holds none of its own",
            node.name
        ));
    }
    match (target, &target_address) {
        (Some(target), Some(at)) if !target.parameters.contains_key("of") => {
            node.parameters.insert(VIEW_OF.to_string(), OverseerValue::String(at.clone()));
        }
        _ => {
            node.parameters.remove(VIEW_OF);
        }
    }
    node.parameters.insert(VIEW_AT.to_string(), OverseerValue::String(address.to_string()));
    if problems.is_empty() {
        node.parameters.remove(crate::bases::ERROR);
    } else {
        node.parameters
            .insert(crate::bases::ERROR.to_string(), OverseerValue::String(problems.join("; ")));
    }
    node.parameters.insert(GRID_MADE.to_string(), OverseerValue::Boolean(true));
    node.parameters.insert(CALENDAR_RANGE.to_string(), OverseerValue::String(said));
    true
}

/// Fills a calendar with its cells: one for each day in view and one for each day its block
/// wrote, made from its `entry=` and named by the date, `2026-11-04`, in date order. As a grid's,
/// a cell is an instance's inherited field: only what the block wrote is saved, and a cell set
/// since is written into the block. Unlike a grid's, every date is a cell the calendar may hold -
/// the range is only what is in view - so a day written outside it is kept with nothing said, and
/// only a name that is no date is a problem.
///
/// The range may be a formula - `today()`, a date a button steps - so it is worked out here, at
/// the calendar's place in the document, and the calendar is made again whenever what it gives
/// moves: the days now in view are added, and of the cells already there those written or set are
/// kept, with any held or reached; the rest, copies of the template for days no longer in view,
/// go, so that a calendar holds what it would have opened with.
/// Not in a template being made ready to copy, which is at no address of the document: each copy
/// is made where it lands.
///
/// Returns whether it changed anything.
pub(super) fn make_calendar_cells(
    node: &mut OverseerNode,
    all_nodes: &[OverseerNode],
    missed: &mut Vec<String>,
) -> bool {
    if !WORKING_OUT.with(|on| on.borrow().is_empty()) {
        return false;
    }
    let address = WALKED.with(|w| w.borrow().0.join("/"));
    let path = crate::addressing::name_path(all_nodes, &address)
        .unwrap_or_else(|| address.split('/').map(str::to_string).collect());
    if node.parameters.contains_key("of") {
        return make_calendar_view(node, &address, &path, all_nodes);
    }
    let range = calendar_range(node, &path, all_nodes);
    let said = calendar_said(node, &address, &path, all_nodes);
    let made = node.parameters.contains_key(GRID_MADE);
    if made
        && matches!(node.parameters.get(CALENDAR_RANGE), Some(OverseerValue::String(s)) if *s == said)
        && !wakes_a_day(node, &address)
    {
        return false;
    }
    let cell = match cell_of_entry(node, all_nodes, missed) {
        Err(why) => {
            node.parameters
                .insert(crate::bases::ERROR.to_string(), OverseerValue::String(why));
            node.parameters
                .insert(GRID_MADE.to_string(), OverseerValue::Boolean(true));
            node.parameters
                .insert(CALENDAR_RANGE.to_string(), OverseerValue::String(said));
            return true;
        }
        Ok(None) => return false,
        Ok(Some(cell)) => cell_made_ready(node, &cell),
    };
    // Each view's days, with what its own `entry=` gives them - see `make_calendar_view`.
    type View = (String, Option<(chrono::NaiveDate, chrono::NaiveDate)>, Vec<(crate::types::Name, OverseerValue)>, bool);
    let mut views: Vec<View> = views_of(&address, all_nodes)
        .into_iter()
        .map(|(at, view)| {
            let range = view_range(view, &at, all_nodes).ok();
            let given = view_parameters(view, node, all_nodes).unwrap_or_default();
            (at, range, given, draws_a_year(view))
        })
        .collect();
    let days_of = |range: &(chrono::NaiveDate, chrono::NaiveDate)| {
        let (from, to) = *range;
        from.iter_days().take_while(move |day| *day <= to)
    };
    let mut wanted: std::collections::BTreeSet<chrono::NaiveDate> = std::collections::BTreeSet::new();
    if let Ok(own) = &range {
        wanted.extend(days_of(own));
    }
    for (_, view_range, _, _) in &views {
        if let Some(view_range) = view_range {
            wanted.extend(days_of(view_range));
        }
    }
    // And a day an interaction is about - the server reading or writing a day nobody wrote, out
    // of view - made as an action's `calendar_day_cell` would, so that it can be reached at all.
    // It is kept and not drawn: the range below says it is out of view.
    let asked_for = days_wanted_of(&address);
    wanted.extend(asked_for.iter().copied());
    // The days it has no cell for yet. With no room for them it is made as one with nothing in
    // view: the days its block wrote are kept as written, and what an interaction asks for is
    // still there to be reached.
    let there: std::collections::HashSet<chrono::NaiveDate> = node
        .children
        .iter()
        .filter(|day| made && !not_worked_out(day))
        .filter_map(|day| crate::addressing::date_of(&day.name))
        .collect();
    // The days it is about to let go, below, make room for the ones that come in their place.
    if made {
        for day in node.children.iter().filter(|day| {
            crate::addressing::date_of(&day.name).is_some_and(|date| !wanted.contains(&date))
                && !is_held(&address, &day.name)
                && !set_or_written(day)
        }) {
            room::give_back(day);
        }
    }
    let to_make = wanted.iter().filter(|day| !there.contains(day)).count();
    let no_room = room::take(to_make, &cell, &format!("calendar '{}'", node.name)).err();
    if no_room.is_some() {
        wanted = asked_for.iter().copied().collect();
        for (_, view_range, _, _) in views.iter_mut() {
            *view_range = None;
        }
    }
    // A written day that no range holds, and that nothing reaches, is kept as it was written: no
    // template copied onto it and no formula of it worked out, as an entry out of a list's window.
    // A history grows a day at a time and is read a few days at a time, and working out every day
    // ever written on every read made the food tracker's reads grow with its history. A formula
    // that reads such a day - `at(date)`, a total over the days - reaches it, and the document is
    // worked out again with it made - see `note_reached`.
    let kept_as_written = |child: &OverseerNode| {
        crate::addressing::date_of(&child.name).is_some_and(|day| !wanted.contains(&day))
            && !is_held(&address, &child.name)
    };
    let in_view: Vec<chrono::NaiveDate> = wanted.iter().copied().collect();
    if made {
        // A day kept as written that is now in view, or reached, is made a cell like any other.
        let (woken, kept): (Vec<OverseerNode>, Vec<OverseerNode>) = std::mem::take(&mut node.children)
            .into_iter()
            .partition(|c| not_worked_out(c) && !kept_as_written(c));
        // A day nobody wrote or set that no range holds now is let go: it is a copy of the
        // template, and a fresh open would not have made it. Kept, a calendar held across days
        // gained a cell for every day it was held, and one whose clock went back kept every day
        // after the new today.
        let written_names: std::collections::HashSet<&str> = match node.parameters.get(marks::EXPLICIT_OVERRIDES) {
            Some(OverseerValue::String(names)) => names.split(',').collect(),
            _ => std::collections::HashSet::new(),
        };
        let kept: Vec<OverseerNode> = kept
            .into_iter()
            .filter(|c| {
                let Some(day) = crate::addressing::date_of(&c.name) else { return true };
                wanted.contains(&day)
                    || written_names.contains(c.name.as_str())
                    || not_worked_out(c)
                    || is_held(&address, &c.name)
                    || set_or_written(c)
            })
            .collect();
        node.children = kept;
        let held: std::collections::HashSet<chrono::NaiveDate> = node
            .children
            .iter()
            .filter_map(|c| crate::addressing::date_of(&c.name))
            .collect();
        for day in &in_view {
            if !held.contains(day) && !woken.iter().any(|w| w.name == crate::addressing::date_name(*day)) {
                let one = named(&cell, crate::addressing::date_name(*day));
                node.children.push(one);
            }
        }
        // Merged where the block wrote it, as the first make would have - the writer gives the
        // block back by those places.
        for mut written in woken {
            written.parameters.remove(NOT_WORKED_OUT);
            written.parameters.remove(IN_VIEW);
            written.parameters.retain(|key, _| !key.starts_with(IN_VIEW_OF));
            let place = written_here(&written).unwrap_or(0);
            let mut one = named(&cell, written.name.to_string());
            merge_into_field(&mut one, &written, all_nodes);
            mark_written(&mut one, place, 0);
            node.children.push(one);
        }
    } else {
        let written = std::mem::take(&mut node.children);
        let mut days: std::collections::BTreeSet<chrono::NaiveDate> = in_view.iter().copied().collect();
        days.extend(
            written
                .iter()
                .filter(|w| !kept_as_written(w))
                .filter_map(|w| crate::addressing::date_of(&w.name)),
        );
        node.children = days
            .into_iter()
            .map(|day| named(&cell, crate::addressing::date_name(day)))
            .collect();
        node.parameters
            .insert(marks::FROM_TEMPLATE.to_string(), OverseerValue::Boolean(true));
        if !written.is_empty() {
            let names: Vec<String> = written.iter().map(|w| w.name.to_string()).collect();
            node.parameters.insert(
                marks::EXPLICIT_OVERRIDES.to_string(),
                OverseerValue::String(names.join(",")),
            );
            // A day kept as written has no cell to merge into, and is kept as the block wrote it.
            merge_node(node, &written, all_nodes);
            for day in node.children.iter_mut() {
                if !day.parameters.contains_key(marks::TEMPLATE_NODE) && kept_as_written(day) {
                    day.parameters
                        .insert(NOT_WORKED_OUT.to_string(), OverseerValue::String(address.clone()));
                }
            }
        }
    }
    // Days in date order; what is no day, kept from the block, after them as it was written.
    node.children
        .sort_by_key(|c| crate::addressing::date_of(&c.name).map_or((1, None), |day| (0, Some(day))));
    let (first, last) = match &range {
        Ok((from, to)) if no_room.is_none() => (Some(*from), Some(*to)),
        _ => (None, None),
    };
    let own_year = draws_a_year(node);
    for child in node.children.iter_mut() {
        if let Some(day) = crate::addressing::date_of(&child.name) {
            let seen = first.is_some_and(|f| f <= day) && last.is_some_and(|l| day <= l);
            child.parameters.insert(IN_VIEW.to_string(), OverseerValue::Boolean(seen));
            child.parameters.retain(|key, _| {
                !key.starts_with(IN_VIEW_OF)
                    && !key.starts_with(VIEW_PARAMETER)
                    && !key.strip_prefix(marks::COMPUTED_PREFIX).is_some_and(|k| k.starts_with(VIEW_PARAMETER))
            });
            // Whether a year draws the day as a square, and whether anything draws it in full.
            let (mut as_square, mut in_full) = (seen && own_year, seen && !own_year);
            for (at, view_range, given, year) in &views {
                let seen = view_range.is_some_and(|(f, l)| f <= day && day <= l);
                child
                    .parameters
                    .insert(format!("{}{}", IN_VIEW_OF, at), OverseerValue::Boolean(seen));
                if seen {
                    as_square |= *year;
                    in_full |= !*year;
                    for (key, value) in given {
                        child
                            .parameters
                            .insert(format!("{}{}@{}", VIEW_PARAMETER, at, key), value.clone());
                    }
                }
            }
            let held = is_held(&address, &child.name);
            if as_square && !in_full && !asked_for.contains(&day) && !held {
                child.parameters.insert(DRAWN_BY_STYLE.to_string(), OverseerValue::Boolean(true));
                let name = child.name.clone();
                set_lists_aside(&mut child.children, Some((&address, &name)));
                child.parameters.remove(READS_NOTED);
            } else {
                child.parameters.remove(DRAWN_BY_STYLE);
                set_lists_aside(&mut child.children, None);
                // A day worked out in full, in view or not: what reads it from outside is what
                // the next working out guesses it will reach - the day shown now among the
                // grid's after a step to another. Worked out only because it is held, it is one
                // the guess woke - see `Guessing`.
                if not_worked_out(child) {
                    child.parameters.remove(READS_NOTED);
                } else {
                    let only_held = held && !in_full && !asked_for.contains(&day);
                    note_reads_of(child, &address, only_held);
                }
            }
        }
    }
    let not_days: Vec<&str> = node
        .children
        .iter()
        .map(|c| c.name.as_str())
        .filter(|name| crate::addressing::date_of(name).is_none())
        .collect();
    let mut problems = Vec::new();
    if let Err(why) = &range {
        problems.push(why.clone());
    }
    problems.extend(no_room);
    if !not_days.is_empty() {
        problems.push(format!(
            "calendar '{}' holds days, and {} is none",
            node.name,
            not_days.join(", ")
        ));
    }
    if problems.is_empty() {
        node.parameters.remove(crate::bases::ERROR);
    } else {
        node.parameters.insert(
            crate::bases::ERROR.to_string(),
            OverseerValue::String(problems.join("; ")),
        );
    }
    node.parameters
        .insert(GRID_MADE.to_string(), OverseerValue::Boolean(true));
    node.parameters
        .insert(CALENDAR_RANGE.to_string(), OverseerValue::String(said));
    true
}

/// Whether this is a mark laying a document out puts on a node - see `resolve_layout_parameters`.
pub(super) fn is_layout_mark(key: &str) -> bool {
    key == marks::EFFECTIVE_LAYOUT || key == marks::LABEL_LAYOUT || key == marks::EFFECTIVE_ALIGNMENT
}

/// Lets a calendar a base gave go back to unmade, before a document's block writes days into it.
///
/// The base's calendar arrives made, its days copies of the template for the range the base
/// worked out - none, when the range is a formula of the base's that did not work out there. The
/// days the block wrote then had no cell to be merged into and were added bare, and the calendar,
/// made already, was not made again: a written day held only what it wrote. Unmade, the calendar
/// is made with the block's days as one the document wrote itself.
pub(super) fn unmake_calendar(calendar: &mut OverseerNode) {
    if calendar.parameters.remove(GRID_MADE).is_none() {
        return;
    }
    calendar.parameters.remove(CALENDAR_RANGE);
    calendar.parameters.remove(marks::FROM_TEMPLATE);
    calendar.parameters.remove(marks::EXPLICIT_OVERRIDES);
    calendar
        .children
        .retain(|day| crate::addressing::date_of(&day.name).is_none() || set_or_written(day));
}

/// Whether a calendar's cell, or anything in it, was written in the block or set since it was
/// made: what a calendar keeps of a day that has left its range - see `make_calendar_cells`.
fn set_or_written(cell: &OverseerNode) -> bool {
    [marks::WRITTEN_AT, marks::FREEZE_PENDING, marks::EXPLICIT_OVERRIDES, marks::EXPLICIT_CHILD_OVERRIDE]
        .iter()
        .any(|mark| cell.parameters.contains_key(mark))
        || cell.children.iter().any(set_or_written)
}

/// Whether a calendar keeps as written, or draws by its style alone, a day that is held or wanted
/// now, and so has to be made again for it - see `make_calendar_cells`.
fn wakes_a_day(node: &OverseerNode, address: &str) -> bool {
    if !node.children.iter().any(|c| not_worked_out(c) || drawn_by_style(c)) {
        return false;
    }
    let wanted = days_wanted_of(address);
    node.children.iter().any(|c| {
        (not_worked_out(c) || drawn_by_style(c))
            && (is_held(address, &c.name)
                || crate::addressing::date_of(&c.name).is_some_and(|day| wanted.contains(&day)))
    })
}

/// The cell of a day a calendar has none for - one out of view nobody wrote, which an action
/// names to set - made from the calendar's entry, for `add_calendar_day` to put in. Made while the
/// document is only read, so that the caller need not copy it to hold the calendar mutably while
/// the entry's template is looked up elsewhere in it.
pub fn calendar_day_cell(calendar: &OverseerNode, day: &str, root: &[OverseerNode]) -> Option<OverseerNode> {
    crate::addressing::date_of(day)?;
    if calendar.children.iter().any(|c| c.name == day) {
        return None;
    }
    let Ok(Some(cell)) = cell_of_entry(calendar, root, &mut Vec::new()) else { return None };
    let mut one = one_cell(calendar, &cell, day.to_string());
    one.parameters.insert(IN_VIEW.to_string(), OverseerValue::Boolean(false));
    Some(one)
}

/// Puts a day's cell made by `calendar_day_cell` in its place among the calendar's days. Returns
/// whether it did.
pub fn add_calendar_day(calendar: &mut OverseerNode, one: OverseerNode) -> bool {
    let Some(date) = crate::addressing::date_of(&one.name) else { return false };
    if calendar.children.iter().any(|c| c.name == one.name) {
        return false;
    }
    let at = calendar
        .children
        .iter()
        .position(|c| crate::addressing::date_of(&c.name).is_none_or(|other| other > date))
        .unwrap_or(calendar.children.len());
    calendar.children.insert(at, one);
    true
}

/// Whether a calendar's range has moved since its cells were made - a guarded date stepped by a
/// button, a day turned over - so that the document has to be made again for the days now in
/// view. Writing a value is otherwise no change of shape, and the paths that work out only what
/// a write reached ask this.
pub fn calendars_moved(nodes: &[OverseerNode]) -> bool {
    !moved_calendars(nodes, true).is_empty()
}

/// The address of each calendar whose range has moved since its cells were made - see
/// `calendars_moved` - or of the first one only, for a caller that only asks whether there is one.
fn moved_calendars(nodes: &[OverseerNode], first_only: bool) -> Vec<String> {
    // Asked after every write, so a document without a calendar is told so by a walk that builds
    // no paths.
    fn holds_one(children: &[OverseerNode]) -> bool {
        children.iter().any(|c| c.node_type == "calendar" || holds_one(&c.children))
    }
    if !holds_one(nodes) {
        return Vec::new();
    }
    fn walk(
        children: &[OverseerNode],
        root: &[OverseerNode],
        trail: &mut Vec<String>,
        level: &mut crate::addressing::Level,
        first_only: bool,
        moved: &mut Vec<String>,
    ) {
        for node in children {
            if first_only && !moved.is_empty() {
                return;
            }
            if not_worked_out(node) {
                continue;
            }
            let wrapper = crate::addressing::is_wrapper(node);
            if !wrapper {
                trail.push(level.segment(&node.name));
            }
            if node.node_type == "calendar" {
                let address = trail.join("/");
                let path = crate::addressing::name_path(root, &address)
                    .unwrap_or_else(|| trail.clone());
                let said = calendar_said(node, &address, &path, root);
                if !matches!(node.parameters.get(CALENDAR_RANGE), Some(OverseerValue::String(s)) if *s == said)
                    || wakes_a_day(node, &address)
                {
                    moved.push(address);
                }
            } else if wrapper {
                walk(&node.children, root, trail, level, first_only, moved);
            } else {
                walk(&node.children, root, trail, &mut crate::addressing::Level::default(), first_only, moved);
            }
            if !wrapper {
                trail.pop();
            }
        }
    }
    let mut moved = Vec::new();
    walk(nodes, nodes, &mut Vec::new(), &mut crate::addressing::Level::default(), first_only, &mut moved);
    moved
}

// Following a calendar whose range moved, rather than working the document out whole.
//
// A step of the day shown moves a calendar's range, and the days in view are others. Working the
// whole document out again for that cost a food tracker as much as opening it: every meal of
// every day held, for the two days that changed. So the calendar is made again where it is, as a
// working out would make it, the days that came into view are made from its template, and only
// what reads the calendar or those days is worked out - which the dependency graph says, and only
// the caller holds it. A caller that has it lends it here for as long as it works out a change.
thread_local! {
    pub(super) static CALENDAR_READERS: std::cell::RefCell<Option<Box<CalendarReaders>>> =
        const { std::cell::RefCell::new(None) };
    pub(super) static CALENDARS_WHOLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A question for the dependency graph: which paths to work out.
pub type AskTheGraph = dyn Fn(&crate::dependencies::Graph) -> Vec<String>;

/// The graph lent by a caller, asked a question - see `following_calendars_by`. `None` when there
/// is no graph to ask.
pub type CalendarReaders = dyn Fn(&AskTheGraph) -> Option<Vec<String>>;

/// Work out a change with the graph `readers` lends to ask, should a calendar's range move - see
/// `resolve_specific_fields`. Without it a moved calendar is worked out whole, as it always was.
pub fn following_calendars_by<T>(
    readers: impl Fn(&AskTheGraph) -> Option<Vec<String>> + 'static,
    work: impl FnOnce() -> T,
) -> T {
    let _lent = crate::scoped::put(&CALENDAR_READERS, Some(Box::new(readers)));
    work()
}

/// Whether a caller's graph is lent on this thread - see `following_calendars_by`.
pub fn follows_calendars() -> bool {
    CALENDAR_READERS.with(|r| r.borrow().is_some())
}

/// Work a moved calendar out whole while this runs, whatever a caller lends - for a test that
/// compares following it with what working the document out whole gives.
pub fn working_calendars_out_whole<T>(work: impl FnOnce() -> T) -> T {
    let _whole = crate::scoped::put_value(&CALENDARS_WHOLE, true);
    work()
}

/// Whether a day is worked out in full: neither kept as written nor drawn by its style alone.
fn in_full(day: &OverseerNode) -> bool {
    !not_worked_out(day) && !drawn_by_style(day)
}

/// Whether a day is worked out only as far as the square a year draws it as - see `DRAWN_BY_STYLE`.
fn a_square(day: &OverseerNode) -> bool {
    !not_worked_out(day) && drawn_by_style(day)
}

/// The marks making a calendar puts on a day for what shows it, which a day's contexts and the
/// readers of the calendar may go by. Not what a view's parameters worked out to, which making it
/// takes off every day - see `calendars_again`.
fn view_marks(day: &OverseerNode) -> Vec<(String, OverseerValue)> {
    let mut marks: Vec<(String, OverseerValue)> = day
        .parameters
        .iter()
        .filter(|(key, _)| {
            let key: &str = key.as_ref();
            key == IN_VIEW
                || key == DRAWN_BY_STYLE
                || key == NOT_WORKED_OUT
                || key.starts_with(IN_VIEW_OF)
                || key.starts_with(VIEW_PARAMETER)
        })
        .map(|(key, value)| (key.to_string(), value.clone()))
        .collect();
    marks.sort_by(|a, b| a.0.cmp(&b.0));
    marks
}

/// Make every calendar whose range moved again where it is, and the days that came into view from
/// its template, as a working out would, with the days `guess` holds held. Gives the paths to work
/// out: every node of a day made or shown differently, and what the graph says reads the calendar,
/// any of its days that changed, or any the guess holds.
/// `None` for what this cannot decide - a calendar a mount brought in, a day holding a mount, a
/// template that could not be found, no graph to ask - and the document is then worked out whole,
/// which starts from what was made here and makes nothing of it differently.
pub(super) fn calendars_again(
    nodes: &mut [OverseerNode],
    guess: &[(String, String)],
) -> Option<std::collections::HashSet<String>> {
    let moved = moved_calendars(nodes, false);
    // A calendar a mount brought in is made in its own file - see `FormulaEvaluator::outside_mounts`.
    let not_mounted = crate::formula_evaluator::FormulaEvaluator::outside_mounts(
        nodes,
        moved.iter().map(|at| (at.clone(), String::new())).collect(),
    );
    if not_mounted.len() != moved.len() {
        return None;
    }
    let mut changed: Vec<String> = Vec::new();
    let mut under: Vec<String> = Vec::new();
    let mut targets: std::collections::HashSet<String> = std::collections::HashSet::new();
    for address in &moved {
        let at = crate::addressing::indices_at_path(nodes, address)?;
        let segments: Vec<String> = address.split('/').map(str::to_string).collect();
        // Its days taken out while it is made, so the rest of the document is read where it is,
        // without a copy of the whole - as `window_again` does.
        let mut calendar = {
            let slot = crate::addressing::node_at_indices_mut(nodes, &at)?;
            let days = std::mem::take(&mut slot.children);
            let mut calendar = slot.clone();
            calendar.children = days;
            calendar
        };
        let squares_before: std::collections::HashSet<String> = calendar
            .children
            .iter()
            .filter(|day| a_square(day))
            .map(|day| day.name.to_string())
            .collect();
        let before: std::collections::HashMap<String, (bool, Vec<(String, OverseerValue)>)> = calendar
            .children
            .iter()
            .map(|day| (day.name.to_string(), (in_full(day), view_marks(day))))
            .collect();
        let walked = crate::scoped::put(&WALKED, (segments.clone(), vec![crate::addressing::Level::default()]));
        let _counting = room::counting(std::slice::from_ref(&calendar));
        let mut missed = Vec::new();
        make_calendar_cells(&mut calendar, nodes, &mut missed);
        // The days that came into view, made from the template as the working out's walk makes
        // them once their calendar has made them its cells.
        let mut made = Vec::new();
        for day in calendar.children.iter_mut() {
            // A square that was one already has its colour, and one that was worked out in full is
            // made; one new to the range is made as any day is, or it would be drawn without its
            // colour.
            let was_full = before.get(day.name.as_str()).is_some_and(|(full, _)| *full);
            let still_a_square = a_square(day) && squares_before.contains(day.name.as_str());
            if not_worked_out(day) || was_full || still_a_square {
                continue;
            }
            let mut trail = segments.clone();
            trail.push(day.name.to_string());
            WALKED.with(|w| *w.borrow_mut() = (trail, vec![crate::addressing::Level::default()]));
            for _ in 0..10 {
                if !resolve_node_templates(day, nodes, &mut missed) {
                    break;
                }
            }
            let one = std::slice::from_mut(day);
            hold_numbers_as_declared(one);
            crate::spellings::report(one);
            crate::entry_picker::report(one);
            made.push(day.name.clone());
        }
        drop(walked);
        let holds_a_mount = calendar.children.iter().any(|day| made.contains(&day.name) && holds_mount(day));
        if let Some(slot) = crate::addressing::node_at_indices_mut(nodes, &at) {
            *slot = calendar;
        }
        if !missed.is_empty() || holds_a_mount {
            return None;
        }
        changed.push(address.clone());
        let calendar = crate::addressing::node_at_path(nodes, address)?;
        let mut shown_otherwise = Vec::new();
        for day in &calendar.children {
            let path = format!("{}/{}", address, day.name);
            let full = in_full(day);
            // What a view's parameters come to on the day - the colour of its square - is taken
            // off every day the calendar is made again with, and worked out with the day's own
            // formulas.
            if !not_worked_out(day) && day.parameters.iter().any(|(key, _)| key.starts_with(VIEW_PARAMETER)) {
                targets.insert(path.clone());
            }
            match before.get(day.name.as_str()) {
                // Made just now, or shown otherwise than it was: every node of it is worked out,
                // and what reads it.
                _ if made.contains(&day.name) => shown_otherwise.push(path),
                Some((was_full, marks)) if full && (!was_full || *marks != view_marks(day)) => {
                    shown_otherwise.push(path)
                }
                // Out of view now, and kept: what reads it reads it as it is kept.
                Some((true, _)) if !full => {
                    changed.push(path.clone());
                    under.push(path.clone());
                    targets.extend(paths_within(day, &path));
                }
                _ => {}
            }
        }
        // Let go of: what read it reads nothing there now.
        for (name, (was_full, _)) in &before {
            if *was_full && !calendar.children.iter().any(|day| &day.name == name) {
                let path = format!("{}/{}", address, name);
                changed.push(path.clone());
                under.push(path);
            }
        }
        for path in shown_otherwise {
            let at = crate::addressing::indices_at_path(nodes, &path)?;
            crate::contexts::resolve_contexts_within(nodes, &at);
            lay_out_within(nodes, &at);
            let day = crate::addressing::node_at_path(nodes, &path)?;
            if a_square(day) {
                // Its style alone, not the fields under it - see `DRAWN_BY_STYLE`.
                targets.insert(path.clone());
                for context in day.children.iter().take_while(|c| crate::contexts::is_copy(c)) {
                    targets.extend(paths_within(context, &format!("{}/{}", path, context.name)));
                }
            } else {
                targets.extend(paths_within(day, &path));
            }
            changed.push(path.clone());
            under.push(path);
        }
    }
    // And what reads a day the guess holds from outside it, read again for the guess to be checked
    // - see `resolve_specific_fields`. Not what reads it from inside, a day's totals reading its
    // meals: nothing in it changed.
    let held: Vec<String> = guess
        .iter()
        .filter(|(list, _)| moved.contains(list))
        .map(|(list, day)| format!("{}/{}", list, day))
        .collect();
    let ask = move |graph: &crate::dependencies::Graph| {
        let mut reached = changed.clone();
        reached.extend(graph.read_under_any(&under));
        let mut paths = graph.nodes_to_work_out_again(&reached);
        paths.extend(graph.read_from_outside_of(&held));
        paths
    };
    targets.extend(CALENDAR_READERS.with(|r| r.borrow().as_ref().map(|readers| readers(&ask)))??);
    if profile_enabled() {
        eprintln!(
            "[PHASE]   calendars made again in place: {} moved, {} path(s) to work out",
            moved.len(),
            targets.len()
        );
    }
    Some(targets)
}
