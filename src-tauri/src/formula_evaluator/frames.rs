//! Mounted files: where their nodes are in the host, and the frames their formulas are worked out in.

use crate::marks;
use crate::types::{OverseerNode, OverseerValue};
use std::cell::RefCell;
use super::FormulaEvaluator;

/// A node a mount brought in from another file, as the pass's document has it.
///
/// Its formulas are that file's, and are worked out in it: `/tracker_v2/standing`, a name above
/// the mounted node, the file's own mount of the food catalogue - none of them is in the host. So
/// a formula of anything at or under `at` is worked out in the `Frame` of the file instead, at
/// the same place there. Only the contexts come from the host, the frame having the host's
/// copies of them at the mount after its own top - see `FrameRoots`.
pub(super) struct Boundary {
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

/// What a host keeps of a node a mount brought in - see `FormulaEvaluator::mounted_values_kept`.
///
/// A mounted node's formulas are worked out in its file's `Frame`, which differs from the file
/// worked out on its own only in the host's contexts beside its top, and in the clock, which the
/// host reads later. So a value of the file's that looked up none of those names at its top, and
/// read nothing that did, is the same in the frame as on its own: the host takes it as the mount
/// brought it in, and works out again only the rest. Without this every mounted formula was worked
/// out twice on every open - 110 to 140 ms of each for the body weight tracker.
pub struct KeptMount {
    /// The host's path to the node the mount brought in.
    pub at: Vec<String>,
    /// Where that node is in its own file.
    pub source: Vec<String>,
    /// The nodes of the file, by their paths there, that are worked out again in the host.
    pub outside: std::collections::HashSet<String>,
}

impl KeptMount {
    /// Whether the host takes the values of its node at `path` as the mount brought them in.
    pub fn keeps(&self, path: &[String], node: &OverseerNode) -> bool {
        if path.len() < self.at.len() || path[..self.at.len()] != self.at[..] {
            return false;
        }
        let own: Vec<&str> =
            self.source.iter().chain(&path[self.at.len()..]).map(String::as_str).collect();
        !self.outside.contains(&own.join("/")) && FormulaEvaluator::worked_out_whole(node)
    }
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
pub(super) struct FrameRoots {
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
    pub(super) static SHARED_IN_PASS: RefCell<Vec<std::sync::Arc<FrameRoots>>> = const { RefCell::new(Vec::new()) };
    /// Whether `SHARED_IN_PASS` holds any, asked first: most passes hand out no frame at all.
    pub(super) static ANY_SHARED_IN_PASS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// Several threads' passes read the same frame at once, through references the lock does not
// cover - which is sound only while a node has no interior mutability.
pub(super) const _: fn() = || {
    fn shared_between_threads<T: Sync>() {}
    shared_between_threads::<OverseerNode>();
};

impl FormulaEvaluator {
    /// Where a formula at `path` in `root` is to be worked out: in the frame of the mounted file
    /// it is in, at its place there - see `Boundary`. `None` when it is the pass's document's own,
    /// or the root is not the pass's document.
    pub(super) fn in_its_own_document(path: &[String], root: &[OverseerNode]) -> Option<(&'static [OverseerNode], Vec<String>)> {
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
    pub(super) fn document_of<'a>(node: &OverseerNode, root: &'a [OverseerNode]) -> &'a [OverseerNode] {
        Self::path_in_pass(node)
            .filter(|(pass_root, _)| pass_root.as_ptr() == root.as_ptr())
            .and_then(|(pass_root, path)| Self::in_its_own_document(&path, pass_root))
            .map_or(root, |(frame, _)| frame)
    }

    /// Every node a mount brought in from a file, named as the resolver names it.
    pub(super) fn boundaries_in(root: &[OverseerNode]) -> Vec<Boundary> {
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
                let step = if top { n.name.to_string() } else { level.segment(&n.name) };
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
                        at.push(brought.name.to_string());
                        let source = match text(n, crate::actions::MOUNT_PATH) {
                            Some(p) if !p.is_empty() => p.split('/').map(str::to_string).collect(),
                            _ => vec![brought.name.to_string()],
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

    /// For each node a mount brought into `root`, which of its values the host can take as its file
    /// worked them out on its own, rather than work them out again in the file's frame - see
    /// `KeptMount`. Nothing for a mount whose file is no longer held as it read it.
    pub fn mounted_values_kept(root: &[OverseerNode]) -> Vec<KeptMount> {
        Self::boundaries_in(root)
            .into_iter()
            .filter_map(|boundary| {
                let (reading, reads) = crate::actions::ActionExecutor::mounted_reads(&boundary.file)?;
                // Recorded as the very reading the mount brought in, or of no use for it.
                if boundary.stamp.rsplit('|').next() != Some(reading.to_string().as_str()) {
                    return None;
                }
                let names: Vec<String> = boundary.copies.iter().map(|copy| copy.name.to_string()).collect();
                Some(KeptMount { at: boundary.at, source: boundary.source, outside: reads.reading_from_outside(&names) })
            })
            .collect()
    }

    /// For each node a mount brought into `root` from part of a file, the chip records of the
    /// lists its fields' `vocabulary` names in that file outside the part - see
    /// `marks::MOUNT_VOCABULARIES` - as that parameter's text, or `None` when it names none. Each
    /// node by its path in `root`, as `addressing::node_at_path` takes it.
    ///
    /// Such a list is not in the host at all: the page has nothing to draw the chips from but
    /// these, read from the file as the mount read it.
    pub fn vocabularies_outside_mounts(root: &[OverseerNode]) -> Vec<(String, Option<String>)> {
        fn text(node: &OverseerNode) -> Option<String> {
            [marks::COMPUTED_VALUE, "value"]
                .into_iter()
                .filter_map(|key| node.parameters.get(key))
                .find(|value| !matches!(value, OverseerValue::Formula(_) | OverseerValue::Null))
                .map(FormulaEvaluator::value_to_string)
                .filter(|s| !s.is_empty())
        }
        // The vocabularies the fields in what a mount brought in name; a mount within is read in
        // its own file, and its fields' lists are that file's.
        fn named(nodes: &[OverseerNode], out: &mut Vec<String>) {
            for node in nodes {
                if let Some(OverseerValue::String(said)) = node.parameters.get(crate::contexts::VOCABULARY) {
                    for path in said.split(',') {
                        let path = crate::contexts::unmarked(path).trim_matches('/').to_string();
                        if !path.is_empty() && !out.contains(&path) {
                            out.push(path);
                        }
                    }
                }
                if node.node_type != "mount" {
                    named(&node.children, out);
                }
            }
        }
        fn records(list: &OverseerNode) -> Vec<serde_json::Value> {
            let key = match list.parameters.get("key") {
                Some(OverseerValue::String(key)) if !key.is_empty() => key.as_str(),
                _ => "tag",
            };
            let template = crate::partsums::template_of(list).map(|(_, template)| template);
            let field = |entry: &OverseerNode, name: &str| {
                FormulaEvaluator::accessible_child(entry, name).and_then(text).or_else(|| {
                    template.as_ref().and_then(|t| FormulaEvaluator::accessible_child(t, name)).and_then(text)
                })
            };
            let mut out: Vec<serde_json::Value> = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for entry in &list.children {
                let Some(keyed) = field(entry, key) else { continue };
                if !seen.insert(keyed.clone()) {
                    continue;
                }
                let mut record = serde_json::Map::new();
                record.insert("key".to_string(), serde_json::Value::String(keyed));
                for name in FormulaEvaluator::VOCABULARY_FIELDS {
                    if name == key {
                        continue;
                    }
                    if let Some(value) = field(entry, name) {
                        record.insert(name.to_string(), serde_json::Value::String(value));
                    }
                }
                out.push(serde_json::Value::Object(record));
            }
            // The entries of its parts not read, as the file's own resolution gave them.
            if let Some(OverseerValue::String(said)) = list.parameters.get(marks::PARTS_VOCABULARY) {
                if let Ok(serde_json::Value::Array(unread)) = serde_json::from_str::<serde_json::Value>(said) {
                    for record in unread {
                        let keyed = record.get("key").and_then(|k| k.as_str()).map(str::to_string);
                        if keyed.is_some_and(|k| seen.insert(k)) {
                            out.push(record);
                        }
                    }
                }
            }
            out
        }
        Self::boundaries_in(root)
            .into_iter()
            .filter_map(|boundary| {
                let at = boundary.at.join("/");
                let brought = crate::addressing::node_at_path(root, &at)?;
                let mut paths = Vec::new();
                named(std::slice::from_ref(brought), &mut paths);
                let own = boundary.source.join("/");
                paths.retain(|path| !(path == &own || path.starts_with(&format!("{own}/"))));
                if paths.is_empty() {
                    return Some((at, None));
                }
                let (reading, file) = crate::actions::ActionExecutor::mounted_reading(&boundary.file)?;
                // Read from the reading the mount brought in, or left as it was.
                if boundary.stamp.rsplit('|').next() != Some(reading.to_string().as_str()) {
                    return None;
                }
                let mut lists = serde_json::Map::new();
                for path in paths {
                    if let Some(list) = crate::addressing::find(&file, &path).filter(|n| n.node_type == "list") {
                        lists.insert(path, serde_json::Value::Array(records(list)));
                    }
                }
                let said = (!lists.is_empty()).then(|| serde_json::Value::Object(lists).to_string());
                Some((at, said))
            })
            .collect()
    }

    /// Whether a node's values are all worked out as its parameters stand - the reading of a
    /// mounted file holds it so, unless a window left it out or it asks to be frozen.
    pub fn worked_out_whole(node: &OverseerNode) -> bool {
        if Self::unworked(&node.parameters) || node.parameters.contains_key("freeze") {
            return false;
        }
        node.parameters.iter().all(|(key, value)| match value {
            OverseerValue::Formula(f)
                if key != "value"
                    && key != "fallback"
                    && key != "default"
                    && !marks::is_template_key(key)
                    && !f.trim_start().starts_with('|') =>
            {
                node.parameters.contains_key(&marks::computed_of(key))
            }
            _ => true,
        })
    }

    /// These entries, leaving out those of lists a mount brought in - what `reached_in_mounts`
    /// would find a file to read again for.
    pub fn outside_mounts(nodes: &[OverseerNode], entries: Vec<(String, String)>) -> Vec<(String, String)> {
        if entries.is_empty() {
            return entries;
        }
        let boundaries = Self::boundaries_in(nodes);
        let within = |steps: &[String], at: &[String]| steps.len() >= at.len() && steps[..at.len()] == at[..];
        entries
            .into_iter()
            .filter(|(list, _)| {
                let steps: Vec<String> = list.split('/').map(str::to_string).collect();
                !boundaries.iter().any(|b| within(&steps, &b.at) || within(&steps, &b.source))
            })
            .collect()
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
    pub(super) fn copies_beside(root: &[OverseerNode]) -> &[OverseerNode] {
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
    pub(super) fn top_level(root: &[OverseerNode]) -> impl Iterator<Item = &OverseerNode> {
        root.iter().chain(std::iter::once(root).flat_map(|root| Self::copies_beside(root).iter()))
    }

    /// Lets go of the frames nothing will ask for again: those of files that have changed since
    /// they were read, and those of an older reading of a mounted file than those held now, from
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
        let standing: Vec<(String, String, Vec<u64>)> = files
            .into_iter()
            .map(|file| {
                let stamp = crate::actions::mount_stamp(&file);
                let readings = crate::actions::ActionExecutor::readings_held(&file);
                (file, stamp, readings)
            })
            .collect();
        FRAMES.lock().unwrap_or_else(|e| e.into_inner()).retain(|f| {
            let Some((_, stamp, readings)) = standing.iter().find(|(file, _, _)| *file == f.file) else {
                return true;
            };
            let own = f.stamp.split('|').next().unwrap_or_default();
            let of = f.stamp.rsplit('|').next().and_then(|r| r.parse::<u64>().ok());
            let current = if readings.is_empty() { !unheld } else { of.is_some_and(|r| readings.contains(&r)) };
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
}
