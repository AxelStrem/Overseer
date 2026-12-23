//! Finding a node by the path an action names it by, and making the days and cells it names.

use crate::marks;
use crate::types::{OverseerError, OverseerNode, OverseerValue};
use super::ActionExecutor;
use super::report::{note_acted, note_structural};

impl ActionExecutor {
    pub(super) fn split_path_and_param(path: &str) -> (Vec<String>, Option<String>, bool) {
        // returns (segments, explicit_param, anchored)
        let anchored = path.starts_with('/') || path.starts_with("/ ");
        let mut p = path.trim();
        if p.starts_with('/') {
            p = &p[1..];
        }
        let mut explicit_param: Option<String> = None;
        // What is inside brackets is no step of the path: a formula naming a calendar's day,
        // `Days[$(../showing)]`, has slashes and dots of its own.
        let mut depth = 0usize;
        let mut slashes = Vec::new();
        let mut last_dot = None;
        // A key escapes a bracket or a slash of its own with `\`, as an address writes it.
        let mut escaped = false;
        for (at, c) in p.char_indices() {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '[' => depth += 1,
                ']' => depth = depth.saturating_sub(1),
                '/' if depth == 0 => slashes.push(at),
                '.' if depth == 0 => last_dot = Some(at),
                _ => {}
            }
        }
        // support trailing .param on the last segment only, not for ".."
        let last_slash = slashes.last().copied();
        if let Some(d) = last_dot {
            let is_after_slash = last_slash.is_none_or(|s| d > s);
            let is_not_parent = if d > 0 { &p[d - 1..=d] != ".." } else { true };
            let has_rhs = d + 1 < p.len();
            if is_after_slash && is_not_parent && has_rhs {
                let (lhs, rhs) = p.split_at(d);
                explicit_param = Some(rhs[1..].to_string());
                p = lhs;
            }
        }
        let mut segments = Vec::with_capacity(slashes.len() + 1);
        let mut start = 0;
        for at in slashes.into_iter().filter(|at| *at < p.len()) {
            segments.push(p[start..at].trim().to_string());
            start = at + 1;
        }
        segments.push(p[start..].trim().to_string());
        (segments, explicit_param, anchored)
    }

    /// A segment naming a grid's cell by its place, `Board[2,4]` - the column and the row, from
    /// 0 - as the grid's name and the cell's, `C5`.
    fn split_cell_place(seg: &str) -> Option<(&str, String)> {
        let open = seg.rfind('[').filter(|_| seg.ends_with(']'))?;
        let (column, row) = seg[open + 1..seg.len() - 1].split_once(',')?;
        let column: usize = column.trim().parse().ok()?;
        let row: usize = row.trim().parse().ok()?;
        Some((&seg[..open], crate::addressing::cell_name(column, row)))
    }

    /// A segment naming a calendar's cell by a day, `Days[2026-11-04]` or `Days[$(today())]`, as
    /// the calendar's name and the cell's. The formula is worked out where the action is; what it
    /// gives that is no date leaves the segment as it was written.
    fn split_day(seg: &str, owner_path: &[String], nodes: &[OverseerNode]) -> Option<(String, String)> {
        let open = seg.find('[').filter(|_| seg.ends_with(']'))?;
        let inside = seg[open + 1..seg.len() - 1].trim();
        let day = match inside.strip_prefix("$(").and_then(|rest| rest.strip_suffix(')')) {
            Some(formula) => {
                let ctx = Self::action_context(owner_path, nodes);
                match Self::evaluate(formula, &ctx).ok()? {
                    OverseerValue::Date(s) | OverseerValue::Timestamp(s) | OverseerValue::String(s) => {
                        crate::addressing::date_of(s.trim().get(..10)?)?
                    }
                    _ => return None,
                }
            }
            None => crate::addressing::date_of(inside)?,
        };
        Some((seg[..open].to_string(), crate::addressing::date_name(day)))
    }

    /// Makes the cell of each day an action's path names in a calendar that has none for it - a
    /// day out of view nobody wrote - so that the action can set it like any other, and marks a
    /// day nothing is written in yet as new, since this write is what makes it - see
    /// `mark_the_entry_as_new`. The calendar is found as the path itself will be; a path that
    /// names no calendar is left for the action to refuse.
    pub(super) fn make_days_named(nodes: &mut Vec<OverseerNode>, owner_path: &[String], action: &OverseerNode) {
        for param in ["path", "list"] {
            if let Some(OverseerValue::String(target)) = action.parameters.get(param) {
                Self::make_days_written(nodes, owner_path, target);
            }
        }
    }

    /// The same for one path.
    pub(super) fn make_days_written(nodes: &mut Vec<OverseerNode>, owner_path: &[String], target: &str) {
        let (segments, _param, anchored) = Self::split_path_and_param(target);
        if !target.contains('[') && !target.split('/').any(|s| crate::addressing::date_of(s.trim()).is_some()) {
            Self::make_owners_day_written(nodes, owner_path, anchored, &segments);
            return;
        }
        for (at, seg) in segments.iter().enumerate() {
            let mut calendar_segments = segments[..at].to_vec();
            let day = if let Some((calendar, day)) = Self::split_day(seg, owner_path, nodes) {
                calendar_segments.push(calendar);
                day
            } else if let Some(day) = crate::addressing::date_of(seg) {
                crate::addressing::date_name(day)
            } else {
                continue;
            };
            let Some(indices) = Self::resolve_target_indices(nodes, owner_path, anchored, &calendar_segments) else {
                continue;
            };
            let is_calendar = Self::node_by_indices(nodes, &indices).is_some_and(|n| n.node_type == "calendar");
            if !is_calendar {
                continue;
            }
            let held = Self::node_by_indices(nodes, &indices).is_some_and(|n| n.children.iter().any(|c| c.name == day));
            if !held {
                let cell = Self::node_by_indices(nodes, &indices)
                    .and_then(|calendar| crate::resolver::calendar_day_cell(calendar, &day, nodes));
                if let (Some(cell), Some(calendar)) = (cell, Self::get_node_mut_by_indices(nodes, &indices)) {
                    if crate::resolver::add_calendar_day(calendar, cell) {
                        note_structural();
                    }
                }
            }
            Self::make_day_new(nodes, &indices, &day);
        }
    }

    /// A day reached by a path that names none: an action of a button inside the day's cell, as
    /// `append (list="../intake")`, whose day is in the button's own path. Each calendar cell the
    /// owner sits in is made new when the target lies inside it - a press in a day that sets a
    /// field outside the day writes nothing in the day, and so does not make it.
    fn make_owners_day_written(nodes: &mut Vec<OverseerNode>, owner_path: &[String], anchored: bool, segments: &[String]) {
        let Some(owner) = Self::find_indices_by_name_path(nodes, owner_path) else { return };
        let calendars: Vec<usize> = (0..owner.len())
            .filter(|&at| Self::node_by_indices(nodes, &owner[..=at]).is_some_and(|n| n.node_type == "calendar"))
            .collect();
        if calendars.is_empty() {
            return;
        }
        let Some(target) = Self::resolve_target_indices(nodes, owner_path, anchored, segments) else { return };
        for at in calendars.into_iter().rev() {
            let Some(cell) = owner.get(..at + 2) else { continue };
            if !target.starts_with(cell) {
                continue;
            }
            let Some(day) = Self::node_by_indices(nodes, cell).map(|n| n.name.clone()) else { continue };
            Self::make_day_new(nodes, &owner[..=at], &day);
        }
    }

    /// Marks a calendar's day as new and freezes its fields, unless the day was written already.
    fn make_day_new(nodes: &mut [OverseerNode], calendar: &[usize], day: &str) {
        let Some(calendar) = Self::get_node_mut_by_indices(nodes, calendar) else { return };
        // A day the block wrote is named among the calendar's overrides when it is read; any
        // other is a cell the template gave, which this write is the first to reach.
        let written = matches!(
            calendar.parameters.get(marks::EXPLICIT_OVERRIDES),
            Some(OverseerValue::String(names)) if names.split(',').any(|n| n == day)
        );
        if !written {
            if let Some(cell) = calendar.children.iter_mut().find(|c| c.name == day) {
                Self::mark_the_entry_as_new(cell);
                crate::resolver::freeze_what_asks_in(cell);
                note_acted();
            }
        }
    }

    /// What an action says when a path it names leads nowhere: `Target not found: ../done`, and
    /// the same with `List` or `Source`.
    pub(super) fn not_found(what: &str, path: &str) -> OverseerError {
        OverseerError::ValidationError(format!("{} not found: {}", what, path))
    }

    /// Where a path an action names leads, from the node the action belongs to, and the parameter
    /// a trailing `.param` picks - or `missing: path` when it leads nowhere. Every action finds
    /// what it works on this way, so a path means the same to each of them.
    pub(super) fn found_at(
        nodes: &Vec<OverseerNode>,
        owner_path: &[String],
        path: &str,
        missing: &str,
    ) -> Result<(Vec<usize>, Option<String>), OverseerError> {
        let (segments, param, anchored) = Self::split_path_and_param(path);
        match Self::resolve_target_indices(nodes, owner_path, anchored, &segments) {
            Some(indices) => Ok((indices, param)),
            None => {
                #[cfg(feature = "debug-resolver")]
                eprintln!("[ACTIONS] {}: {} (owner_path={:?}, anchored={}, segments={:?})", missing, path, owner_path, anchored, segments);
                Err(OverseerError::ValidationError(format!("{}: {}", missing, path)))
            }
        }
    }

    /// As `found_at`, for a value about to be written. An entry holds no context it took unchanged
    /// from its list's template - see `contexts` - so a path into one is given it back first.
    pub(super) fn found_to_write(
        nodes: &mut Vec<OverseerNode>,
        owner_path: &[String],
        target: &str,
    ) -> Result<(Vec<usize>, Option<String>), OverseerError> {
        let missing = match Self::found_at(nodes, owner_path, target, "Target not found") {
            Ok(found) => return Ok(found),
            Err(missing) => missing,
        };
        let (segments, _, anchored) = Self::split_path_and_param(target);
        for reach in (1..segments.len()).rev() {
            let Some(at) = Self::resolve_target_indices(nodes, owner_path, anchored, &segments[..reach]) else {
                continue;
            };
            if crate::contexts::bring_back(nodes, &at, &segments[reach]) {
                return Self::found_at(nodes, owner_path, target, "Target not found").map_err(|_| missing);
            }
        }
        Err(missing)
    }

    /// The text of the formula a parameter of the node at an address holds - which the page is
    /// sent without, once the value it works out is sent beside it. Nothing when there is no such
    /// node or the parameter is no formula.
    pub fn formula_at(nodes: &Vec<OverseerNode>, address: &str, parameter: &str) -> Option<String> {
        let (indices, _) = Self::found_at(nodes, &[], address, "Target not found").ok()?;
        match Self::get_node_ref_by_indices(nodes, &indices)?.parameters.get(parameter)? {
            OverseerValue::Formula(text) => Some(text.to_string()),
            _ => None,
        }
    }

    /// The node a path an action names leads to - see `found_at`.
    pub(super) fn target_at(nodes: &Vec<OverseerNode>, owner_path: &[String], path: &str) -> Result<Vec<usize>, OverseerError> {
        Self::found_at(nodes, owner_path, path, "Target not found").map(|(indices, _)| indices)
    }

    /// The list a path an action names leads to, refused when there is nothing there or it is no
    /// list. `doing` is the action, for the refusal.
    pub(super) fn list_at(
        nodes: &Vec<OverseerNode>,
        owner_path: &[String],
        path: &str,
        doing: &str,
    ) -> Result<Vec<usize>, OverseerError> {
        let (indices, _) = Self::found_at(nodes, owner_path, path, "List not found")?;
        let list = Self::get_node_ref_by_indices(nodes, &indices).ok_or_else(|| Self::not_found("List", path))?;
        if list.node_type != "list" {
            return Err(OverseerError::ValidationError(format!("{}: {} is not a list", doing, path)));
        }
        Ok(indices)
    }

    /// `list_at`, and the field the list's entries are known by: `key_field` when the action says
    /// one, else the list's own `key`, refused when there is neither.
    pub(super) fn keyed_list_at(
        nodes: &Vec<OverseerNode>,
        owner_path: &[String],
        path: &str,
        key_field: &str,
        doing: &str,
    ) -> Result<(Vec<usize>, String), OverseerError> {
        let indices = Self::list_at(nodes, owner_path, path, doing)?;
        if !key_field.is_empty() {
            return Ok((indices, key_field.to_string()));
        }
        match Self::get_node_ref_by_indices(nodes, &indices).and_then(|list| list.parameters.get("key")) {
            Some(OverseerValue::String(key)) => Ok((indices, key.clone())),
            _ => Err(OverseerError::ValidationError(format!(
                "{}: no key-field said, and {} has no key",
                doing, path
            ))),
        }
    }

    /// Resolve a mutable reference to a node given a base owner path and target path string.
    pub(super) fn resolve_target_indices(
        nodes: &Vec<OverseerNode>,
        owner_path: &[String],
        anchored: bool,
        segments: &[String],
    ) -> Option<Vec<usize>> {
        // For anchored paths (starting with '/'): treat as absolute from root
        // For relative paths: use the owner_path as the base
        // A path that begins with a name an `each` gave starts from the item it stands for.
        if !anchored {
            if let Some((first, rest)) = segments.split_first() {
                if let Some(at) = Self::bound_node(nodes, first) {
                    if rest.is_empty() {
                        return Some(at);
                    }
                    let from = Self::build_disambiguated_path(nodes, &at);
                    return Self::resolve_target_indices(nodes, &from, false, rest);
                }
            }
        }
        let bases: Vec<Vec<String>> = if anchored {
            vec![Vec::new()]
        } else {
            vec![owner_path.to_vec()]
        };

        for base in bases {
            // Build absolute name path by applying segments (support "..")
            let mut abs = base.clone();
            let mut valid = true;
            // `..` climbs as far as the top of the document, and no further. A node at the top -
            // a field in an unnamed div there, which is no step - has the top as its parent, as
            // a formula's `..` does.
            let min_len = 0;
            for seg in segments {
                // The node the action belongs to, as a formula's `./` is.
                if seg == "." {
                    continue;
                }
                if seg == ".." {
                    // Up to the enclosing node the document actually names. A `div` used to
                    // group fields for layout is not something an author thinks of as
                    // containing anything, and stopping on one makes `../items` resolve a
                    // level too shallow - so a button written beside a list stops finding it
                    // the moment the fields around it are grouped.
                    loop {
                        if abs.len() > min_len {
                            abs.pop();
                        } else {
                            valid = false;
                            break;
                        }
                        let landed_on_wrapper = Self::find_indices_by_name_path(nodes, &abs)
                            .and_then(|indices| Self::node_by_indices(nodes, &indices))
                            .map(crate::addressing::is_wrapper)
                            .unwrap_or(false);
                        if !landed_on_wrapper {
                            break;
                        }
                    }
                    if !valid {
                        break;
                    }
                } else if seg.is_empty() {
                    continue;
                } else if let Some((grid, cell)) = Self::split_cell_place(seg) {
                    abs.push(grid.to_string());
                    abs.push(cell);
                } else if let Some((calendar, day)) = Self::split_day(seg, owner_path, nodes) {
                    abs.push(calendar);
                    abs.push(day);
                } else {
                    abs.push(seg.clone());
                }
            }
            if !valid {
                continue;
            }
            #[cfg(feature = "debug-resolver")]
            eprintln!(
                "[ACTIONS] resolve_target_indices: base={:?} segs={:?} => abs={:?}",
                base, segments, abs
            );
            if let Some(indices) = Self::find_indices_by_name_path(nodes, &abs) {
                return Some(indices);
            }
        }
        None
    }

    pub(super) fn node_by_indices<'a>(nodes: &'a [OverseerNode], indices: &[usize]) -> Option<&'a OverseerNode> {
        let (first, rest) = indices.split_first()?;
        let mut node = nodes.get(*first)?;
        for index in rest {
            node = node.children.get(*index)?;
        }
        Some(node)
    }

    pub(crate) fn find_indices_by_name_path(nodes: &[OverseerNode], path: &[String]) -> Option<Vec<usize>> {
        if path.is_empty() {
            return None;
        }
        // Split a segment of the form "name[n]" into (name, position): the n-th entry of the
        // list it names, counting from 0, and from the end when n is negative - so a press can
        // reach the entry it has just appended to a list that has no key to name it by.
        fn split_position(seg: &str) -> (&str, Option<i64>) {
            if let (Some(open), true) = (seg.rfind('['), seg.ends_with(']')) {
                if let Ok(n) = seg[open + 1..seg.len() - 1].trim().parse::<i64>() {
                    return (&seg[..open], Some(n));
                }
            }
            (seg, None)
        }
        // The entry at a position in a list, negative counting from the end. Only the entries
        // are counted: a handler, a context or a wrapper the list also holds is none of them.
        fn entries(node: &OverseerNode) -> Vec<usize> {
            (0..node.children.len())
                .filter(|i| {
                    let c = &node.children[*i];
                    c.node_type != "on" && !crate::contexts::is_context(c) && !crate::addressing::is_wrapper(c)
                })
                .collect()
        }
        // A whole step written `[key]`, as the key it names, with the escapes `addressing::escape`
        // writes taken off.
        fn key_step(seg: &str) -> Option<String> {
            let inside = seg.strip_prefix('[')?.strip_suffix(']')?;
            let mut key = String::with_capacity(inside.len());
            let mut chars = inside.chars();
            while let Some(c) = chars.next() {
                key.push(if c == '\\' { chars.next().unwrap_or('\\') } else { c });
            }
            Some(key)
        }
        fn at_position(node: &OverseerNode, n: i64) -> Option<usize> {
            let entries = entries(node);
            let count = entries.len() as i64;
            let at = if n < 0 { count + n } else { n };
            (0..count).contains(&at).then(|| entries[at as usize])
        }
        // Parse a segment of the form "name#k" into (name, ordinal)
        fn parse_seg(seg: &str) -> (&str, Option<usize>) {
            if let Some(hash_pos) = seg.rfind('#') {
                let (base, ord_str) = seg.split_at(hash_pos);
                if let Ok(k) = ord_str[1..].parse::<usize>() {
                    return (base, Some(k));
                }
            }
            (seg, None)
        }
        // Effective display name used by the frontend: prefer name, then node_type
        fn eff_name(n: &OverseerNode) -> &str {
            if !n.name.is_empty() {
                &n.name
            } else {
                &n.node_type
            }
        }
        fn matches_base(effective: &str, base: &str) -> bool {
            effective == base || effective.starts_with(&format!("{}__", base))
        }
        // A context's worked-out copy stands first among its container's children, and is never
        // written - see `contexts`. What a path names is the declaration the document wrote, so a
        // write to `mode` or `theme/accent` reaches the file.
        fn is_named(n: &OverseerNode, base: &str) -> bool {
            !crate::contexts::is_copy(n) && matches_base(eff_name(n), base)
        }
        // Every descendant named `target` that is reached through transparent nodes only, as the
        // index chain from `cur`, in document order. Not only the first: a template declared in a
        // hidden div and an unnamed instance of it beside that div are both named by the
        // template's name, and the path goes on into whichever holds its next step.
        fn child_chains(cur: &OverseerNode, target: &str, out: &mut Vec<Vec<usize>>, prefix: &mut Vec<usize>) {
            for (i, ch) in cur.children.iter().enumerate() {
                prefix.push(i);
                // A wrapper is no step, so a step `div` never names one by its type.
                if is_named(ch, target) && !crate::addressing::is_wrapper(ch) {
                    out.push(prefix.clone());
                } else if ch.is_hierarchy_transparent {
                    child_chains(ch, target, out, prefix);
                }
                prefix.pop();
            }
        }
        // The node a numbered step `name#k` names: the k-th of that name among everything the
        // level holds, with the wrappers looked through, as `build_disambiguated_path` and
        // `addressing::Level` number it - so a press's own path, and every path relative to it,
        // reads back the node it was built from, though each of two cards sits in a row of its
        // own. As the index chain from `cur`.
        fn find_kth_through_wrappers(level: &[OverseerNode], target: &str, k: usize) -> Option<Vec<usize>> {
            fn walk(nodes: &[OverseerNode], target: &str, k: usize, met: &mut usize, prefix: &mut Vec<usize>) -> bool {
                for (i, n) in nodes.iter().enumerate() {
                    prefix.push(i);
                    if crate::addressing::is_wrapper(n) {
                        if walk(&n.children, target, k, met, prefix) {
                            return true;
                        }
                    } else if eff_name(n) == target {
                        if *met == k {
                            return true;
                        }
                        *met += 1;
                    }
                    prefix.pop();
                }
                false
            }
            let mut chain = Vec::new();
            walk(level, target, k, &mut 0, &mut chain).then_some(chain)
        }
        fn descend<'a>(mut node: &'a OverseerNode, chain: &[usize]) -> &'a OverseerNode {
            for idx in chain {
                node = &node.children[*idx];
            }
            node
        }
        // The rest of the path from `cur`, as the index chain under it: each candidate for a step
        // tried in turn, the first that resolves the whole of what follows taken.
        fn walk(cur: &OverseerNode, rest: &[String]) -> Option<Vec<usize>> {
            let Some(seg) = rest.first() else { return Some(Vec::new()) };
            // A path going on into an entry the window left unworked reaches it - see
            // `resolver::note_reached`.
            crate::resolver::note_reached(cur);
            // A step `[key]` is the entry of the list reached so far whose key field holds that
            // key, as an address names it - so a path copied from the page or the API reaches
            // the same entry in a press.
            if let Some(key) = key_step(seg) {
                let at = crate::addressing::key_field(cur).and_then(|field| {
                    entries(cur).into_iter().find(|i| {
                        crate::addressing::key_of(&cur.children[*i], field).as_deref() == Some(key.as_str())
                    })
                });
                let Some(at) = at else {
                    crate::resolver::note_missed_under(cur);
                    return None;
                };
                let mut chain = vec![at];
                chain.append(&mut walk(&cur.children[at], &rest[1..])?);
                return Some(chain);
            }
            let (seg, position) = split_position(seg);
            let (base, ord) = parse_seg(seg);
            // Not past a mount: what it holds is named under it by the node its source names, which
            // may share its name - the project template's `definition/definition`.
            if eff_name(cur) == base && ord.is_none() && position.is_none() && cur.node_type != "mount" {
                // Segment refers to current node by name; continue
                return walk(cur, &rest[1..]);
            }
            let candidates = match ord {
                Some(k) => find_kth_through_wrappers(&cur.children, base, k)
                    .filter(|chain| !crate::contexts::is_copy(descend(cur, chain)))
                    .into_iter()
                    .collect(),
                None => {
                    let mut out = Vec::new();
                    child_chains(cur, base, &mut out, &mut Vec::new());
                    out
                }
            };
            if candidates.is_empty() {
                // Perhaps in a part of the list it has not read - see `resolver::note_missed_under`.
                crate::resolver::note_missed_under(cur);
                return None;
            }
            candidates.into_iter().find_map(|mut chain| {
                let mut next = descend(cur, &chain);
                if let Some(n) = position {
                    let at = at_position(next, n)?;
                    chain.push(at);
                    next = &next.children[at];
                }
                let mut tail = walk(next, &rest[1..])?;
                chain.append(&mut tail);
                Some(chain)
            })
        }

        // The first segment, among the roots or under them through wrappers: the top is a level
        // like any other, a wrapper there no step and a repeated name counted through them.
        let (first, first_position) = split_position(&path[0]);
        let (base, ord) = parse_seg(first);
        let mut roots: Vec<Vec<usize>> = Vec::new();
        match ord {
            Some(k) => {
                if let Some(chain) = find_kth_through_wrappers(nodes, base, k) {
                    if !crate::contexts::is_copy(descend(&nodes[chain[0]], &chain[1..])) {
                        roots.push(chain);
                    }
                }
            }
            None => {
                for (i, n) in nodes.iter().enumerate() {
                    if is_named(n, base) && !crate::addressing::is_wrapper(n) {
                        roots.push(vec![i]);
                    } else {
                        let mut prefix = vec![i];
                        child_chains(n, base, &mut roots, &mut prefix);
                    }
                }
            }
        }
        roots.into_iter().find_map(|mut chain| {
            let mut cur = descend(&nodes[chain[0]], &chain[1..]);
            if let Some(n) = first_position {
                let at = at_position(cur, n)?;
                chain.push(at);
                cur = &cur.children[at];
            }
            let mut tail = walk(cur, &path[1..])?;
            chain.append(&mut tail);
            Some(chain)
        })
    }

    pub(super) fn get_node_mut_by_indices<'a>(
        nodes: &'a mut [OverseerNode],
        indices: &[usize],
    ) -> Option<&'a mut OverseerNode> {
        let (first, rest) = indices.split_first()?;
        rest.iter().try_fold(nodes.get_mut(*first)?, |node, index| node.children.get_mut(*index))
    }

    pub(super) fn get_node_ref_by_indices<'a>(
        nodes: &'a [OverseerNode],
        indices: &[usize],
    ) -> Option<&'a OverseerNode> {
        Self::node_by_indices(nodes, indices)
    }

    /// The indices of the node a press or typed text names by its path of names.
    pub(super) fn owner_indices_by_path(nodes: &[OverseerNode], path: &[String]) -> Option<Vec<usize>> {
        if path.is_empty() {
            return None;
        }
        Self::find_indices_by_name_path(nodes, path)
    }
}
