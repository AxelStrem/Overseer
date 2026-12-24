//! The names of the marks the engine leaves on a node: parameters it sets for itself, each
//! starting with `_`, which no document writes. They are named here once, so that a mark spelt
//! wrong is a compile error rather than a mark nothing reads.
//!
//! Each module that owns a group of them still offers its own short names (`parts::READ`,
//! `bases::ERROR`, ...), which are these constants under another name.
//!
//! The seven nearly every node carries - `_template_node`, `_explicit_child_override`, the two
//! layouts, `_original_type`, `_written_at` and `_written_up` - are held by `types::Params` in a
//! few bytes rather than as parameters of their own, and read and written as any other. So is
//! `_template_<parameter>` while it holds what its parameter holds: a bit beside the parameter.

/// Whether `key` is one of the marks a template leaves on a node: `_template_node`, and
/// `_template_<parameter>` for each parameter whose value is the template's. They say what the
/// writer leaves out of the instance's file, and are no part of the document.
///
/// `_template_type` is one of them, and the only one the page reads as well - the type the
/// template gave the node, by which the page draws it - so what is sent to the page leaves out
/// every key this says yes to but that one: see `types.rs`, `only_for_writing_back`.
pub fn is_template_key(key: &str) -> bool {
    key.starts_with(TEMPLATE_PREFIX)
}

/// The mark saying the value `key` has is the template's: `_template_<key>`.
pub fn template_of(key: impl std::fmt::Display) -> String {
    format!("{TEMPLATE_PREFIX}{key}")
}

/// The mark the worked-out value of the formula in `key` is kept under: `_computed_<key>`.
pub fn computed_of(key: impl std::fmt::Display) -> String {
    format!("{COMPUTED_PREFIX}{key}")
}

// What a template gave a node, which the writer leaves out of the file.

pub const TEMPLATE_PREFIX: &str = "_template_";

pub const TEMPLATE_NODE: &str = "_template_node";

pub const TEMPLATE_ORIGIN: &str = "_template_origin";

pub const TEMPLATE_TYPE: &str = "_template_type";

pub const TEMPLATE_VALUE: &str = "_template_value";

pub const FROM_TEMPLATE: &str = "_from_template";

pub const ORIGINAL_TYPE: &str = "_original_type";

/// On a held textbox: which of the page's paths it is.
pub const TYPED_FROM: &str = "_typed_from";

pub const IMPLICIT: &str = "_implicit";

/// The parameter a list entry keeps what was stacked on its list's template in, as written:
/// `- <Catalog/[apple]> { }` keeps `Catalog/[apple]`. An instance keeps its whole reference,
/// `<Card, Fancy>`, where it always kept the one.
pub const STACKED: &str = "_stacked";

/// The parameter marking a list entry the template gave, rather than one the instance wrote.
///
/// A list's entries inherit as a div's children do: the template's come first, and the
/// instance's after them. The template's are the template's to change - the writer leaves them
/// out of the instance's file, and nothing done in the instance edits, moves or removes them.
pub const ENTRY_FROM_TEMPLATE: &str = "_entry_from_template";

// What a write or an instance's own block set, which the writer writes.

pub const EXPLICIT_CHILD_OVERRIDE: &str = "_explicit_child_override";

pub const EXPLICIT_OVERRIDES: &str = "_explicit_overrides";

/// On a template inside an instance of another file's node that the instance's block wrote onto:
/// what the base's lists inside the instance make their entries from - see `resolver::BroughtIn`.
pub const OVERRIDDEN_TEMPLATE: &str = "_overridden_template";

pub const WRITTEN_AT: &str = "_written_at";

pub const WRITTEN_UP: &str = "_written_up";

/// Set on a node by whatever writes to it - the page's edit and an action's - and never by the
/// template's text: a template's own overrides carry every other mark an edit carries, and
/// copying a template takes it off. It is what says an edit inside an instance a template holds
/// is the entry's own.
pub const EDITED_HERE: &str = "_edited_here";

/// On the node a press was made on, true, and on what surrounds it, false, while the press's
/// actions run - see `pressed`.
pub const PRESSED: &str = "_pressed";

pub const FREEZE_PENDING: &str = "_freeze_pending";

// A parameter's worked-out value, kept beside the formula it came from.

pub const COMPUTED_BARS: &str = "_computed_bars";

pub const COMPUTED_DEFAULT: &str = "_computed_default";

pub const COMPUTED_FALLBACK: &str = "_computed_fallback";

pub const COMPUTED_HIDDEN: &str = "_computed_hidden";

pub const COMPUTED_KIND: &str = "_computed_kind";

pub const COMPUTED_LABEL: &str = "_computed_label";

pub const COMPUTED_LAZY: &str = "_computed_lazy";

pub const COMPUTED_LINK: &str = "_computed_link";

pub const COMPUTED_MOVABLE: &str = "_computed_movable";

pub const COMPUTED_MUTABLE: &str = "_computed_mutable";

pub const COMPUTED_PREFIX: &str = "_computed_";

pub const COMPUTED_PRELOAD: &str = "_computed_preload";

pub const COMPUTED_SERIES: &str = "_computed_series";

pub const COMPUTED_SOURCE: &str = "_computed_source";

pub const COMPUTED_VALUE: &str = "_computed_value";

pub const COMPUTED_X_MAX: &str = "_computed_x_max";

pub const COMPUTED_X_MIN: &str = "_computed_x_min";

pub const COMPUTED_Y_MAX: &str = "_computed_y_max";

pub const COMPUTED_Y_MIN: &str = "_computed_y_min";

// How the page lays a node out.

pub const EFFECTIVE_LAYOUT: &str = "_effective_layout";

pub const LABEL_LAYOUT: &str = "_label_layout";

pub const EFFECTIVE_ALIGNMENT: &str = "_effective_alignment";

pub const COLUMNS: &str = "_columns";

pub const UI_SORT_KEY: &str = "_ui_sort_key";

// Mounts - the names the notes give are `actions`'s.

/// The file a mount was read from, on the mount - see `mounts_held`.
pub const MOUNT_FILE: &str = "_mount_file";

/// How that file stood when it was read - see `mount_stamp`.
pub const MOUNT_STAMP: &str = "_mount_stamp";

/// The files a mounted file's own mounts were read from, and how each stood then, on the mount
/// that brought it in - see `mounts_held`. Each as `file`, a unit separator, `stamp`, and a
/// record separator between them, characters no path or stamp holds.
pub const MOUNT_WITHIN: &str = "_mount_within";

/// Where the node a mount brought in is in its own file, its steps joined by `/` - see
/// `formula_evaluator`'s `Frame`.
pub const MOUNT_PATH: &str = "_mount_path";

/// On a node a mount brought in from part of a file: the chip records of the lists its fields'
/// `vocabulary` names in that file outside the part, which the host does not hold - a JSON object
/// from each list's path in its own file to an array of records shaped as `PARTS_VOCABULARY`'s,
/// `{"cat/Kinds": [{"key": "a", "name": "..."}]}`. See
/// `FormulaEvaluator::vocabularies_outside_mounts`.
pub const MOUNT_VOCABULARIES: &str = "_mount_vocabularies";

pub const MOUNT_STATUS: &str = "_mount_status";

pub const MOUNT_ERROR: &str = "_mount_error";

// Templates of other files - the names the notes give are `bases`'s.

/// The parameter an instance or a list is given when the template it names could not be had -
/// its file missing or unparsable, the node not in it, or an instance that holds itself.
pub const INHERIT_ERROR: &str = "_inherit_error";

/// The parameter an instance of another file's template is given: that file's full path. The
/// resolver lets go of the reference once the copy is made, and a document held worked out has to
/// know which files it was made from - see `held`.
pub const INHERIT_FROM: &str = "_inherit_from";

// Contexts - the names the notes give are `contexts`'s.

/// The parameter marking a worked-out copy, which the writer leaves out of the file.
pub const CONTEXT_COPY: &str = "_context_copy";

// The parser - the names the notes give are `parser`'s.

/// Where the parser keeps why it passed over text it could not read - see `unread_at`.
pub const PARSE_ERROR: &str = "_parse_error";

/// On a node read out of a line with text on it that could not be read. The line may have been
/// read as several nodes, and the writer keeps them on it - see `Unread::mark_pieces`.
pub const PIECE_OF_A_LINE: &str = "_piece_of_a_line";

/// On a node whose block stands inside too many others to be read - see `deep::BLOCKS_DEEP`. All the
/// block holds is text no node has.
pub const TOO_DEEP: &str = "_too_deep";

// Lists kept in parts - the names the notes give are `parts`'s.

/// On an entry: the key of the part it was read from, or is to be written to. Never written.
pub const PART: &str = "_part";

pub const PARTS_PREFIX: &str = "_parts_";

/// On a list with parts: the folder its parts are kept in. Says the parts have been read in, so
/// a tree worked out again does not read them twice.
pub const PARTS_FOLDER: &str = "_parts_folder";

/// On a list with parts: every part read, as lines of `file`, a tab, and how it stood then - see
/// `actions::mount_stamp`. What a document held worked out is only as current as.
pub const PARTS_READ: &str = "_parts_read";

/// On a list with parts: why one of them could not be had, or an entry has no part to go to.
pub const PARTS_PROBLEM: &str = "_parts_problem";

/// On a list with parts: the parts not read, oldest first, one key a line - see `bring_in`.
pub const PARTS_UNREAD: &str = "_parts_unread";

/// On a list with parts: how many parts it has not read, for the page's note under the list.
pub const PARTS_LEFT_UNREAD: &str = "_parts_left_unread";

/// On a list with parts not read: how many entries those parts hold, for the page's note under
/// the list. Counted from each part's summary, kept as the part stands - see `partsums::summary` -
/// so a part is read for it once and not again until it changes. Not said when a part cannot be
/// read.
pub const PARTS_ENTRIES_UNREAD: &str = "_parts_entries_unread";

/// On a list with parts not read: its address, as what reaches past it names it.
pub const PARTS_ADDRESS: &str = "_parts_address";

/// On a list with parts not read: the lines of `PARTS_READ` for those parts, oldest first.
pub const PARTS_UNREAD_STAMPS: &str = "_parts_unread_stamps";

/// On a list with parts not read: the key its entries' template is kept under - see `keep_template`.
pub const PARTS_TEMPLATE: &str = "_parts_template";

/// On a windowed list with parts: what in the document names it so that every part is read - for
/// the document's author, who can rewrite it as a chain its parts' summaries answer.
pub const PARTS_READ_WHOLE: &str = "_parts_read_whole";

/// On a list with parts not read that a vocabulary names: what the vocabulary takes of the
/// entries in those parts - each one's key, and the fields its chip is drawn from - as a JSON
/// array of objects, `[{"key": "a", "title": "..."}]`. Read from the summaries of its parts, so
/// a chip naming an old entry draws as it would with the list read whole, and nothing reads the
/// parts for it - see `names_the_list`.
pub const PARTS_VOCABULARY: &str = "_parts_vocabulary";

// Views, calendars and what is left out of them - the names the notes give are `resolver`'s.

/// The parameter marking an entry the window does not draw.
pub const OUT_OF_VIEW: &str = "_out_of_view";

/// The parameter marking an entry out of view that nothing reaches, and so nothing works out. It
/// holds the name its list is reached by - see `note_reached`.
pub const NOT_WORKED_OUT: &str = "_not_worked_out";

/// On a node nothing works out that is no entry of its own: the entry of the list `NOT_WORKED_OUT`
/// names that a read of it brings in - the day of a calendar a list in a square is in, see
/// `set_lists_aside`.
pub const BROUGHT_IN_WITH: &str = "_brought_in_with";

/// On a worked-out entry whose reads from outside are noted - a calendar's day worked out in full,
/// an entry out of a list's window worked out because a working out held it: the list it is in.
/// What reached it is what the next working out of the document guesses it will reach - see
/// `resolver::Guessing`.
pub const READS_NOTED: &str = "_reads_noted";

/// How many of a list's entries were left out of view.
pub const LEFT_OUT_OF_VIEW: &str = "_left_out_of_view";

/// Set on a grid or an array once its cells are made, so that a later pass leaves them as they are.
pub const GRID_MADE: &str = "_grid_made";

/// On a calendar: the days in view its cells were last made for, `2026-11-01..2026-11-30`, or
/// why it has none. Compared with the range worked out again, it says whether the calendar has
/// to be made again - see `calendars_moved`.
pub const CALENDAR_RANGE: &str = "_calendar_range";

/// On a cell of a calendar: whether its day is in view. A day outside it is kept, never drawn,
/// and not among `cells()`.
pub const IN_VIEW: &str = "_in_view";

/// On a cell of a calendar: that its day is drawn by a `view="year"` alone - a square coloured
/// by its style - and nowhere in full. Only its own formulas are worked out then, the style among
/// them, and nothing under it: a heatmap of a year of days cost a full day's formulas, charts and
/// all, for each square. A formula reading a field of such a day works that field out where it
/// reads it, as it does any formula nobody has worked out yet. Not on a day held or wanted, which
/// is worked out in full - see `make_calendar_cells`. Its lists are not made at all - see
/// `set_lists_aside`.
pub const DRAWN_BY_STYLE: &str = "_drawn_by_style";

/// On a view - a calendar with `of=`, which draws another calendar's days with its own range and
/// layout: the address of the calendar it shows.
pub const VIEW_OF: &str = "_view_of";

/// On a calendar with `events=`: the address of the list whose entries it draws over its days.
pub const EVENTS_OF: &str = "_events_of";

/// On a calendar with `events=`: why its entries cannot be drawn - the name is no list, or no
/// `start=` says which of their fields is the day they begin.
pub const EVENTS_PROBLEM: &str = "_events_problem";

/// On a view: its own address, which names it on the days it shows - see `IN_VIEW_OF`.
pub const VIEW_AT: &str = "_view_at";

/// On a cell of a calendar that has views, followed by a view's address: whether the day is in
/// that view's range.
pub const IN_VIEW_OF: &str = "_in_view@";

/// On a cell of a calendar that has views, followed by a view's address, `@` and a parameter's
/// name: what the view's own `entry=` gives that parameter, worked out at the cell like any of
/// the cell's own - see `view_parameters`.
pub const VIEW_PARAMETER: &str = "_view@";

/// On a context copy among a calendar's cell's children, followed by nothing: the address of the
/// view whose own `entry=` declares the contexts it holds - each a copy worked out at the cell,
/// which the view draws in place of the cell's own and nothing else draws. Named
/// `_view_context@<n>`, the view's place among those showing the calendar, so that no lookup of
/// the cell's own contexts meets it - see `contexts`.
pub const VIEW_CONTEXT: &str = "_view_context";

// Spellings - the names the notes give are `spellings`'s.

/// Where the page and the preview find what `report` found on a node.
pub const SPELLING_PROBLEM: &str = "_spelling_problem";

// Entry pickers - the names the notes give are `entry_picker`'s.

/// Where the page and the preview find a parameter that names no field of each entry.
pub const PICKER_PROBLEM: &str = "_picker_problem";

// Tabs sent as stubs - the names the notes give are `tab_stubs`'s.

/// Marks a tab sent without what it holds.
pub const STUB: &str = "_stub";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_mark_is_a_template_key() {
        for key in [TEMPLATE_NODE, TEMPLATE_ORIGIN, TEMPLATE_TYPE, TEMPLATE_VALUE] {
            assert!(is_template_key(key), "{key}");
        }
        assert!(is_template_key(&template_of("label")));
        for key in [FROM_TEMPLATE, ENTRY_FROM_TEMPLATE, ORIGINAL_TYPE, "label", "template"] {
            assert!(!is_template_key(key), "{key}");
        }
    }

    #[test]
    fn a_prefixed_mark_is_its_prefix_and_the_key() {
        assert_eq!(template_of("value"), TEMPLATE_VALUE);
        assert_eq!(computed_of("value"), COMPUTED_VALUE);
    }
}
