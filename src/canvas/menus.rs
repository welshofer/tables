//! The Mac menu bar: every command, dimmed when it doesn't apply and checked when it is on.
//! Quick Actions asks the same questions and runs the same commands.

use super::charts::{ChartKind, words::styles};
use super::fill::Way;
#[cfg(target_os = "macos")]
use super::google::Auto;
use super::layout::{Arrange, Zoom};
use super::{Canvas, MAX_ZOOM, MIN_ZOOM, Table, categories, formats, pivot, view};
use crate::engine::{Format, HAlign, Pos, Rect, VAlign};
use crate::quick::Action;
use rune::{AppHandle, MenuItem, PopupItem, PopupMenu, Tx};
use uuid::Uuid;

#[derive(PartialEq)]
struct CommandTarget {
    canvas: Uuid,
    table: Uuid,
    at: Pos,
    far: Option<Pos>,
    /// Several parts can have the same ends.
    parts: Vec<Rect>,
    selected: Vec<Uuid>,
    chart: Option<Uuid>,
    visible: bool,
}

pub(super) enum Row {
    /// Title, command and shortcut.
    Do(&'static str, &'static str, &'static str),
    More(&'static str, &'static [Row]),
    Line,
}
use Row::{Do, Line, More};

const BAR: &[(&str, &[Row])] = &[
    ("Tables Canvas", &[Do("Settings…", "settings", "cmd+,")]),
    (
        "File",
        &[
            Do("New Canvas", "new", "cmd+n"),
            Do("New from Template…", "new-template", ""),
            Do("Save as Template…", "save-template", ""),
            Do("Duplicate Canvas", "duplicate-canvas", ""),
            Do("Rename Canvas…", "rename-canvas", ""),
            Do("Delete Canvas", "delete-canvas", ""),
            Line,
            Do("Open…", "open", "cmd+o"),
            Do("Import CSV…", "import", ""),
            Do("Share a Copy…", "share", "cmd+shift+e"),
            Do("Export Table as CSV…", "export", ""),
            Do("Export to Excel…", "export-excel", ""),
            Do("Export to Excel with All Notes…", "export-excel-notes", ""),
            Do("Export as Canvas…", "export-canvas", ""),
            #[cfg(target_os = "macos")]
            Do("Export as PDF…", "export-pdf", ""),
            #[cfg(target_os = "macos")]
            Do("Print…", "print", "cmd+p"),
            #[cfg(target_os = "macos")]
            Line,
            #[cfg(target_os = "macos")]
            Do("Google Sheets…", "google", ""),
            #[cfg(target_os = "macos")]
            Do("Update from Google Sheets", "google-update", ""),
            #[cfg(target_os = "macos")]
            Do("Compare with Google Sheets…", "google-compare", ""),
            #[cfg(target_os = "macos")]
            Do("Add Table to Google Sheets…", "google-add", ""),
            #[cfg(target_os = "macos")]
            Do("Open in Google Sheets", "google-visit", ""),
            #[cfg(target_os = "macos")]
            More(
                "Sync Automatically",
                &[
                    Do("Off", "google-live-off", ""),
                    Do("Get Updates", "google-live-updates", ""),
                    Do("Get Updates and Send Edits", "google-live-both", ""),
                ],
            ),
        ],
    ),
    (
        "Edit",
        &[
            Do("Undo", "undo", "cmd+z"),
            Do("Redo", "redo", "cmd+shift+z"),
            Do("Paste Values", "paste-values", "cmd+shift+v"),
            Do("Paste Transposed", "paste-transposed", ""),
            Do("Paste Formats Only", "paste-formats", ""),
            Do("Open Link", "open-link", "cmd+alt+o"),
            Do("Copy Link", "copy-link", ""),
            Do("Duplicate", "duplicate", "cmd+d"),
            Do("Delete", "delete", ""),
            Line,
            Do("Complete While Typing", "autocomplete", ""),
            More(
                "Spelling and Grammar",
                &[
                    Do("Check Spelling While Typing", "spelling", ""),
                    Do("Check Document Now", "spelling-next", "cmd+;"),
                ],
            ),
            Line,
            More(
                "Find",
                &[
                    Do("Find…", "find", "cmd+f"),
                    Do("Find in Notes…", "find-notes", ""),
                    Do("Find and Replace…", "find-replace", "cmd+alt+f"),
                    Do("Find Next", "find-next", "cmd+g"),
                    Do("Find Previous", "find-previous", "cmd+shift+g"),
                    Do("Next Error", "next-error", ""),
                    Do("Previous Error", "previous-error", ""),
                ],
            ),
        ],
    ),
    (
        "Insert",
        &[
            Do("Table", "add-table", ""),
            Do("Pivot Table", "add-pivot", ""),
            More(
                "Chart",
                &[
                    Do("Column", "add-chart", "cmd+shift+k"),
                    Do("Bar", "add-chart-bar", ""),
                    Do("Line", "add-chart-line", ""),
                    Do("Area", "add-chart-area", ""),
                    Do("Scatter", "add-chart-scatter", ""),
                    Do("Pie", "add-chart-pie", ""),
                    Do("Donut", "add-chart-donut", ""),
                ],
            ),
            Do("Function Plot", "add-plot", ""),
            Do("Text Box", "add-text", ""),
            Do("Image…", "add-image", ""),
            More(
                "Shape",
                &[
                    Do("Rectangle", "shape-rectangle", ""),
                    Do("Rounded Rectangle", "shape-rounded", ""),
                    Do("Oval", "shape-oval", ""),
                    Do("Line", "shape-line", ""),
                    Do("Arrow", "shape-arrow", ""),
                ],
            ),
            More(
                "Total",
                &[
                    Do("Sum", "total-sum", "cmd+shift+t"),
                    Do("Average", "total-average", ""),
                    Do("Minimum", "total-min", ""),
                    Do("Maximum", "total-max", ""),
                    Do("Count", "total-count", ""),
                ],
            ),
            More(
                "Date and Time",
                &[
                    Do("Current Date", "stamp-date", ""),
                    Do("Current Time", "stamp-time", ""),
                    Do("Timestamp", "stamp-both", ""),
                ],
            ),
            Line,
            Do("Function…", "function", ""),
            Do("Note…", "note", "cmd+alt+m"),
        ],
    ),
    (
        "Table",
        &[
            Do("Show Title", "show-title", ""),
            Do("Show Caption", "show-caption", ""),
            Do("Edit Caption…", "edit-caption", ""),
            Line,
            Do("Add Row Above", "row-above", "alt+up"),
            Do("Add Row Below", "row-below", "alt+down"),
            Do("Add Column Before", "col-left", "alt+left"),
            Do("Add Column After", "col-right", "alt+right"),
            Do("Move Columns Left", "move-cols-left", "ctrl+cmd+left"),
            Do("Move Columns Right", "move-cols-right", "ctrl+cmd+right"),
            Do("Move Rows Up", "move-rows-up", "ctrl+cmd+up"),
            Do("Move Rows Down", "move-rows-down", "ctrl+cmd+down"),
            Line,
            Do("Delete Rows", "delete-rows", ""),
            Do("Delete Columns", "delete-cols", ""),
            Do("Delete Duplicate Rows…", "delete-duplicates", ""),
            Do("Find Empty Rows…", "empty-rows", ""),
            Do("Split Column…", "split-column", ""),
            More(
                "Clean Up Text",
                &[
                    Do("Trim Spaces", "trim-text", ""),
                    Do("Uppercase", "upper-text", ""),
                    Do("Lowercase", "lower-text", ""),
                    Do("Title Case", "title-text", ""),
                ],
            ),
            More(
                "Join Columns",
                &[
                    Do("With Space", "join-space", ""),
                    Do("With Comma", "join-comma", ""),
                    Do("Without Separator", "join-none", ""),
                ],
            ),
            Do("Fit Selected Columns", "fit-columns", ""),
            Do("Fit Selected Rows", "fit-rows", ""),
            Do("Distribute Columns Evenly", "even-cols", ""),
            Do("Distribute Rows Evenly", "even-rows", ""),
            Line,
            Do("Hide Rows", "hide-rows", ""),
            Do("Hide Columns", "hide-cols", ""),
            Do("Show All Rows", "show-rows", ""),
            Do("Show All Columns", "show-cols", ""),
            Line,
            Do("Merge Cells", "merge-cells", "ctrl+cmd+m"),
            Do("Unmerge Cells", "unmerge-cells", "ctrl+cmd+shift+m"),
            Do("Fill Down", "fill-down", "ctrl+d"),
            Do("Fill Right", "fill-right", "ctrl+r"),
            More(
                "Autofill Cells",
                &[
                    Do("Autofill Down", "autofill-down", "ctrl+shift+d"),
                    Do("Autofill Right", "autofill-right", "ctrl+shift+r"),
                    Do("Autofill Up", "autofill-up", ""),
                    Do("Autofill Left", "autofill-left", ""),
                ],
            ),
            Do("Convert Formulas to Values", "formula-values", ""),
            Do("Transpose", "transpose-table", ""),
            Do("New Table from Selection", "table-from-selection", ""),
            Line,
            Do("Sort Ascending", "sort-up", ""),
            Do("Sort Descending", "sort-down", ""),
            Do("Sort by Several Columns…", "sort-more", ""),
            Do("Filter Rows…", "filter-more", ""),
            Do("Clear Filter", "filter-clear", ""),
            Line,
            Do("Header Row", "header", ""),
            Do("Header Column", "header-col", ""),
            Do("Footer Row", "footer", ""),
            Do("Convert to Plain Table", "plain-table", ""),
            Do("Alternating Rows", "banded", ""),
            Do("Gridlines", "gridlines", ""),
            Do("Freeze First Row", "freeze-row", ""),
            Do("Freeze First Column", "freeze-col", ""),
        ],
    ),
    (
        "Organize",
        &[
            Do("Add Category", "add-category", ""),
            Do("Remove Category", "remove-category", ""),
            Do("Turn Off Categories", "categories", ""),
            Line,
            Do("Collapse All Groups", "collapse-groups", ""),
            Do("Expand All Groups", "expand-groups", ""),
            Line,
            Do("Category Options…", "category-more", ""),
        ],
    ),
    (
        "Format",
        &[
            Do("Bold", "bold", "cmd+b"),
            Do("Italic", "italic", "cmd+i"),
            Do("Underline", "underline", "cmd+u"),
            Do("Strikethrough", "strike", "cmd+shift+x"),
            More(
                "Text Size",
                &[
                    Do("Bigger", "bigger", ""),
                    Do("Smaller", "smaller", ""),
                    Line,
                    Do("10", "size:10", ""),
                    Do("13", "size:13", ""),
                    Do("16", "size:16", ""),
                    Do("20", "size:20", ""),
                    Do("28", "size:28", ""),
                    Do("36", "size:36", ""),
                ],
            ),
            More(
                "Align Text",
                &[
                    Do("Left", "left", ""),
                    Do("Center", "center", ""),
                    Do("Right", "right", ""),
                    Line,
                    Do("Top", "top", ""),
                    Do("Middle", "middle", ""),
                    Do("Bottom", "bottom", ""),
                ],
            ),
            Do("Wrap Text", "wrap", ""),
            More("Borders", super::borders::MENU),
            Line,
            Do("Automatic Format", "auto", ""),
            More("Number", formats::NUMBERS),
            More("Fraction", formats::FRACTIONS),
            Do("Numeral System", "numerals", ""),
            Do("Custom Number Format…", "custom-format", ""),
            More("Currency", formats::MONEY),
            Do("Percent", "percent", ""),
            More("Date and Time", formats::DATES),
            Do("Duration", "duration", ""),
            Do("Plain Text", "text", ""),
            Do("Checkbox", "checkbox", ""),
            Do("Star Rating", "rating", ""),
            Do("Stepper", "stepper", ""),
            Do("Slider", "slider", ""),
            Do("Pop-Up Menu", "choices", ""),
            Line,
            Do("Highlight Cells…", "highlight", ""),
            Line,
            Do("More Decimals", "more-decimals", ""),
            Do("Fewer Decimals", "fewer-decimals", ""),
            Line,
            Do("Copy Style", "copy-style", "cmd+alt+c"),
            Do("Paste Style", "paste-style", "cmd+alt+v"),
            Do("Clear Formatting", "clear-style", ""),
        ],
    ),
    (
        "Arrange",
        &[
            Do("Lock", "lock", "cmd+l"),
            Do("Unlock", "unlock", "cmd+alt+l"),
            Line,
            Do("Bring to Front", "bring-front", "cmd+shift+f"),
            Do("Bring Forward", "bring-forward", "cmd+alt+shift+f"),
            Do("Send Backward", "send-backward", "cmd+alt+shift+b"),
            Do("Send to Back", "send-back", "cmd+shift+b"),
            Line,
            Do("Gather Tables and Charts", "gather", ""),
            Do("Reset Layout", "reset", ""),
            Line,
            More(
                "Align Tables",
                &[
                    Do("Left", "align-left", ""),
                    Do("Center", "align-center", ""),
                    Do("Right", "align-right", ""),
                    Line,
                    Do("Top", "align-top", ""),
                    Do("Middle", "align-middle", ""),
                    Do("Bottom", "align-bottom", ""),
                ],
            ),
            More(
                "Distribute Tables",
                &[
                    Do("Horizontally", "distribute-horizontal", ""),
                    Do("Vertically", "distribute-vertical", ""),
                ],
            ),
        ],
    ),
    (
        "View",
        &[
            Do("Show Sidebar", "sidebar", "cmd+\\"),
            Do("Show Inspector", "inspector", "cmd+alt+i"),
            Do("Focus Inspector", "focus-inspector", ""),
            #[cfg(target_os = "macos")]
            Do("Show Assistant", "assistant", "cmd+alt+a"),
            Do("Show References", "show-references", ""),
            Do("Show Formulas", "show-formulas", "ctrl+`"),
            More("Heatmap", super::heatmap::MENU),
            Line,
            Do("Quick Actions…", "quick", "cmd+k"),
            Line,
            Do("Zoom In", "zoom-in", "cmd+="),
            Do("Zoom Out", "zoom-out", "cmd+-"),
            Do("Actual Size", "zoom-reset", "cmd+0"),
            Do("Fit All in Window", "fit", "cmd+9"),
        ],
    ),
    (
        "Scripts",
        &[
            Do("New Script…", "script-new", ""),
            Do("Edit Script…", "script-edit", ""),
            Line,
            Do("Copy Script", "script-copy", ""),
            #[cfg(target_os = "macos")]
            Do("Run", "script-run", "cmd+r"),
            #[cfg(target_os = "macos")]
            Do("Stop", "script-stop", ""),
        ],
    ),
    (
        "Help",
        &[
            Do("Keyboard Shortcuts", "shortcuts", ""),
            Do("Scripting Guide", "scripting-guide", ""),
            Do("Agents…", "agents", ""),
            Do("Tables Canvas Help", "help", ""),
            Do("Recent Notices…", "notices", ""),
        ],
    ),
];
const HELP: &str = "https://github.com/welshofer/tables#using-canvas";
const STANDARD_EDIT: &[Row] = &[
    Do("Cut", "cut", "cmd+x"),
    Do("Copy", "copy", "cmd+c"),
    Do("Paste", "paste", "cmd+v"),
    Do("Select All", "select-all", "cmd+a"),
    Do("Emoji & Symbols", "emoji", "ctrl+cmd+space"),
];
const STANDARD_WINDOW: &[Row] = &[
    Do("Close Window", "close-window", "cmd+w"),
    Do("Minimize", "minimize", "cmd+m"),
];
const STANDARD_APP: &[Row] = &[
    Do("Hide Tables Canvas", "hide-app", "cmd+h"),
    Do("Hide Others", "hide-others", "cmd+alt+h"),
    Do("Quit Tables Canvas", "quit", "cmd+q"),
];

pub(super) fn keyboard_shortcuts() -> Vec<Action> {
    fn collect(rows: &[Row], menu: &'static str, group: &str, out: &mut Vec<Action>) {
        for row in rows {
            match *row {
                Do(title, id, keys) if !keys.is_empty() => {
                    let title = if group.is_empty() || title.starts_with(group) {
                        title.into()
                    } else {
                        format!("{group}: {title}").into()
                    };
                    out.push(Action {
                        id: id.into(),
                        title,
                        keys: keycaps(keys),
                        menu,
                    });
                }
                More(title, rows) => collect(rows, menu, title, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for &(menu, rows) in BAR {
        collect(rows, menu, "", &mut out);
        if menu == "Edit" {
            collect(STANDARD_EDIT, menu, "", &mut out);
        }
    }
    collect(STANDARD_WINDOW, "Window", "", &mut out);
    collect(STANDARD_APP, "Tables Canvas", "", &mut out);
    out
}

/// How one command appears right now.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    title: Option<String>,
    enabled: bool,
    checked: Option<bool>,
}

#[derive(Default)]
pub(super) struct Bar {
    pub(super) handle: Option<AppHandle<Canvas>>,
    shown: Vec<Look>,
    undo: [String; 2],
    text_focused: bool,
    other_text: bool,
    scripts: Vec<(Action, bool)>,
}

pub(super) fn while_typing(id: &str) -> bool {
    match id {
        "open" | "settings" | "sidebar" | "inspector" | "focus-inspector" | "assistant" => true,
        "fit" | "gather" | "reset" | "zoom-in" | "zoom-out" | "zoom-reset" => true,
        "help" | "shortcuts" | "scripting-guide" | "quick" | "find" | "find-replace" => true,
        "find-next" | "find-previous" | "spelling" | "spelling-next" | "autocomplete" => true,
        "notices" | "show-references" | "show-formulas" => true,
        // These say themselves what has to be finished first.
        "export-canvas" | "share" => true,
        _ => false,
    }
}

fn each(rows: &'static [Row], visit: &mut impl FnMut(&'static str)) {
    for row in rows {
        match row {
            Do(_, id, _) => visit(id),
            More(_, rows) => each(rows, visit),
            Line => {}
        }
    }
}

#[cfg(target_os = "macos")]
fn live(id: &str) -> Option<Auto> {
    Some(match id {
        "google-live-off" => Auto::Off,
        "google-live-updates" => Auto::Updates,
        "google-live-both" => Auto::Both,
        _ => return None,
    })
}

/// `cmd+shift+k` as it stands in a menu: ⇧⌘K.
fn keycaps(keys: &str) -> String {
    let mut out = String::new();
    for (name, sign) in [("ctrl", '⌃'), ("alt", '⌥'), ("shift", '⇧'), ("cmd", '⌘')] {
        out.extend(keys.split('+').any(|key| key == name).then_some(sign));
    }
    let last = match keys.rsplit('+').next().unwrap_or_default() {
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "=" => "+".into(),
        "-" => "−".into(),
        "space" => "Space".into(),
        key => key.to_uppercase(),
    };
    out + &last
}

fn build(rows: &'static [Row], looks: &mut impl Iterator<Item = Look>) -> Vec<MenuItem<Canvas>> {
    rows.iter()
        .map(|row| match *row {
            Line => MenuItem::separator(),
            More(title, rows) => {
                let children = build(rows, looks);
                let enabled = children
                    .iter()
                    .any(|item| !item.is_separator() && item.is_enabled());
                MenuItem::submenu(title, children).enabled(enabled)
            }
            Do(title, id, keys) => {
                let look = looks.next().expect("one look for each command");
                let title = look.title.unwrap_or_else(|| title.into());
                let guarded =
                    title.starts_with("Undo Changes by ") || title.starts_with("Redo Changes by ");
                let expected = title.clone();
                let mut item = MenuItem::with_action(title, move |s: &mut Canvas, tx| {
                    if guarded
                        && s.history.agent_title(id == "redo").as_deref() != Some(expected.as_str())
                    {
                        s.refuse("The undo history changed. Choose the command again.", tx);
                        return;
                    }
                    s.act(id, tx);
                })
                .id(id)
                .enabled(look.enabled);
                if let Some(on) = look.checked {
                    item = item.checked(on);
                }
                match keys.parse() {
                    // The focused field and the grid see a shortcut before the menu does.
                    Ok(keys) => item.key_equivalent(keys).keys_first(),
                    Err(_) => item,
                }
            }
        })
        .collect()
}

fn items(looks: Vec<Look>, native: bool, scripts: Vec<(Action, bool)>) -> Vec<MenuItem<Canvas>> {
    let mut looks = looks.into_iter();
    let mut out = Vec::new();
    for &(menu, rows) in BAR {
        for item in build(rows, &mut looks) {
            if native && matches!(item.item_id(), "undo" | "redo") {
                continue;
            }
            let item = item.menu(menu);
            // Edit already has the standard commands. Paste Values belongs beside Paste.
            out.push(match (menu, item.item_id()) {
                (
                    "Edit",
                    "paste-values" | "paste-transposed" | "paste-formats" | "duplicate" | "delete",
                ) => item.after("paste:"),
                ("Edit", _) => item.after("selectAll:"),
                _ => item,
            });
        }
    }
    out.extend(super::script_menu::items(scripts));
    out
}

/// Every command with the way to it and its shortcut, whether or not it applies right now.
pub(super) fn listed() -> Vec<(String, String)> {
    fn add(path: &str, rows: &[Row], out: &mut Vec<(String, String)>) {
        for row in rows {
            match row {
                Do(title, _, keys) => out.push((format!("{path} > {title}"), keycaps(keys))),
                More(title, rows) => add(&format!("{path} > {title}"), rows, out),
                Line => {}
            }
        }
    }
    let mut out = vec![];
    for (menu, rows) in BAR {
        add(menu, rows, &mut out);
    }
    out
}

/// The menu bar before a workspace is open.
pub(super) fn initial() -> Vec<MenuItem<Canvas>> {
    items(Canvas::new().looks(), !rune::is_headless(), Vec::new())
}

impl Canvas {
    fn command_target(&self) -> CommandTarget {
        let p = self.project();
        CommandTarget {
            canvas: p.id,
            table: p.tables[p.active.0].id,
            at: p.active.1,
            far: p.far,
            parts: if p.several() { p.ranges() } else { vec![] },
            selected: p.selected.iter().map(|&i| p.tables[i].id).collect(),
            chart: p.chart.map(|i| p.charts[i].id),
            visible: p.active_visible(),
        }
    }

    fn keep_command_target(&mut self, target: &CommandTarget, tx: &mut Tx) -> bool {
        if *target == self.command_target() {
            return true;
        }
        self.refuse("The selection changed. Choose the command again.", tx);
        false
    }

    /// Finishing an edit must not move a command onto a different selection.
    pub(super) fn finish_command(&mut self, tx: &mut Tx) -> bool {
        if self.pressing
            || self.panning
            || self.resizing.is_some()
            || self.pull.is_some()
            || !self.drag_origins.is_empty()
        {
            return false;
        }
        let mut target = self.command_target();
        let since = self.project().shifts.len();
        let naming = self.renaming.is_some();
        self.end_rename(true);
        self.finish(true, tx);
        if naming {
            tx.blur();
        }
        let p = self.project();
        if p.tables[p.active.0].id == target.table {
            // The row that was typed in may have gone to its group.
            target.at = p.followed(p.active.0, target.at, since);
        }
        self.keep_command_target(&target, tx)
    }

    pub(super) fn toolbar_alignment(&self, width: f32) -> bool {
        let p = self.project();
        let left = if self.sidebar {
            super::sidebar::WIDTH
        } else {
            0.0
        };
        p.cells_selected() && p.active_visible() && width - left < 760.0
    }

    pub(super) fn toolbar_key(&mut self, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
        if ev.key == rune::Key::Escape {
            if let Some(place) = self.editing {
                tx.focus(place.key(), true);
            } else if !self.go_on_typing(tx) {
                tx.blur();
            }
            return true;
        }
        let arrow = crate::grid::arrow(&ev.key).filter(|_| ev.mods == rune::Mods::default());
        if ev.key == rune::Key::Tab || arrow.is_some() {
            let back = arrow.map_or(ev.mods.shift, |(x, y)| x + y < 0);
            let scope = if ev.key == rune::Key::Tab {
                "canvas-root"
            } else {
                "toolbar"
            };
            if back {
                tx.focus_previous_in(scope, true);
            } else {
                tx.focus_next_in(scope, true);
            }
            return true;
        }
        false
    }

    fn popup_rows(&self, rows: &[Row]) -> PopupMenu {
        rows.iter().fold(PopupMenu::new(), |menu, row| match *row {
            Line => menu.separator(),
            More(title, rows) => {
                let children = self.popup_rows(rows);
                let enabled = rows_enabled(&children);
                menu.submenu_enabled(title, children, enabled)
            }
            Do(title, id, keys) => {
                let mut item =
                    PopupItem::new(id, self.menu_title(id).unwrap_or_else(|| title.into()))
                        .enabled(self.available(id))
                        .checked(self.checked(id).unwrap_or(false));
                if let Ok(keys) = keys.parse() {
                    item = item.key_equivalent(keys);
                }
                menu.item(item)
            }
        })
    }

    pub(super) fn toolbar_menu(&mut self, group: &str, tx: &mut Tx) {
        let captured = self.command_target();
        let rows = BAR
            .iter()
            .find(|(title, _)| *title == group)
            .map(|(_, rows)| *rows);
        let menu = match rows {
            Some(rows) => self.popup_rows(rows),
            None => {
                let rows = BAR.iter().find(|(title, _)| *title == "Format").unwrap().1;
                let mut menu = PopupMenu::new();
                if self.toolbar_alignment(self.window.0)
                    && let Some(row @ More("Align Text", _)) =
                        rows.iter().find(|row| matches!(row, More("Align Text", _)))
                {
                    menu = self.popup_rows(std::slice::from_ref(row)).separator();
                }
                menu.entries.extend(
                    self.popup_rows(&[Do("Quick Actions…", "quick", "cmd+k")])
                        .entries,
                );
                menu
            }
        };
        let key = match group {
            "Insert" => "insert",
            "Arrange" => "arrange",
            _ => "quick",
        };
        tx.popup_menu(menu, key, move |s: &mut Canvas, id, tx| {
            if let Some(id) = id {
                if !s.keep_command_target(&captured, tx) {
                    return;
                }
                s.act(id, tx);
                if id.starts_with("total-")
                    && let Some(place) = s.editing
                {
                    tx.focus(place.key(), true);
                }
                s.go_on_typing(tx);
            } else if let Some(place) = s.editing {
                tx.focus(place.key(), true);
            } else {
                s.go_on_typing(tx);
            }
        });
    }

    pub(super) fn command_tip(&self, id: &str) -> String {
        fn find(rows: &[Row], id: &str) -> Option<(&'static str, &'static str)> {
            rows.iter().find_map(|row| match *row {
                Do(title, command, keys) if command == id => Some((title, keys)),
                More(_, rows) => find(rows, id),
                _ => None,
            })
        }
        let Some((title, keys)) = BAR.iter().find_map(|(_, rows)| find(rows, id)) else {
            return id.into();
        };
        let title = self.menu_title(id).unwrap_or_else(|| title.into());
        if keys.is_empty() {
            title
        } else {
            format!("{title} ({})", keycaps(keys))
        }
    }

    pub(super) fn with_menus(mut self, handle: AppHandle<Self>) -> Self {
        handle.set_color_scheme(self.settings.values.scheme());
        self.menus.handle = Some(handle);
        self
    }

    fn looks(&self) -> Vec<Look> {
        let mut looks = Vec::new();
        for (_, rows) in BAR {
            each(rows, &mut |id| {
                looks.push(Look {
                    title: self.menu_title(id),
                    enabled: self.available(id),
                    checked: self.checked(id),
                });
            });
        }
        looks
    }

    #[cfg(test)]
    pub(super) fn menu_items(&self) -> Vec<MenuItem<Self>> {
        items(self.looks(), false, self.script_actions())
    }

    /// Runs after every handled event, and only touches the menu bar when it would differ.
    pub(super) fn refresh_menus(&mut self, tx: &Tx) {
        self.refresh_text_focus(tx);
        let Some(handle) = &self.menus.handle else {
            return;
        };
        let undo = [("undo", "Undo"), ("redo", "Redo")]
            .map(|(id, title)| self.menu_title(id).unwrap_or_else(|| title.into()));
        if undo != self.menus.undo {
            self.menus.undo = undo.clone();
            #[cfg(not(test))]
            rune::set_labels(move |label| match label {
                rune::Label::Undo => Some(undo[0].clone()),
                rune::Label::Redo => Some(undo[1].clone()),
                _ => None,
            });
        }
        let looks = self.looks();
        let scripts = self.script_actions();
        if (looks != self.menus.shown || scripts != self.menus.scripts)
            && handle
                .set_menu(items(looks.clone(), !rune::is_headless(), scripts.clone()))
                .is_ok()
        {
            self.menus.shown = looks;
            self.menus.scripts = scripts;
        }
    }

    pub(super) fn menu_title(&self, id: &str) -> Option<String> {
        let p = self.project();
        let (r, [cols, rows]) = (p.structure_range(), p.extent());
        let t = &p.tables[p.active.0];
        let below = if t.is_footer(r.max.row) {
            "Above Footer"
        } else {
            "Below"
        };
        let count = |verb: &str, n: u32, one: &str, many: &str| match n {
            1 => format!("{verb} {one}"),
            n => format!("{verb} {n} {many}"),
        };
        Some(match id {
            "undo" | "redo" => {
                if self.menus.text_focused {
                    return None;
                }
                let coming = (id == "undo").then(|| self.images_to_stop()).flatten();
                return coming.or_else(|| self.history.title(id == "redo"));
            }
            _ if categories::named(id) => return self.category_command_title(id),
            "sidebar" if self.sidebar => "Hide Sidebar".into(),
            "inspector" if self.inspector => "Hide Inspector".into(),
            #[cfg(target_os = "macos")]
            "assistant" if self.assistant_shown() => "Hide Assistant".into(),
            "delete-rows" => count("Delete", rows, "Row", "Rows"),
            "delete-cols" => count("Delete", cols, "Column", "Columns"),
            "row-above" => format!("{} Above", count("Add", rows, "Row", "Rows")),
            "row-below" => format!("{} {below}", count("Add", rows, "Row", "Rows")),
            "col-left" => format!("{} Before", count("Add", cols, "Column", "Columns")),
            "col-right" => format!("{} After", count("Add", cols, "Column", "Columns")),
            "fit-columns" => {
                let taken = p.taken(true);
                let cols = t.visible_cols().filter(|&col| taken(col));
                count("Fit", cols.count() as u32, "Column", "Columns")
            }
            "fit-rows" => {
                let taken = p.taken(false);
                let rows = t.visible_rows().filter(|&row| taken(row));
                count("Fit", rows.count() as u32, "Row", "Rows")
            }
            _ if id.starts_with("move-cols-") || id.starts_with("move-rows-") => {
                let (n, one, many, way) = match id {
                    "move-cols-left" => (cols, "Column", "Columns", "Left"),
                    "move-cols-right" => (cols, "Column", "Columns", "Right"),
                    "move-rows-up" => (rows, "Row", "Rows", "Up"),
                    "move-rows-down" => (rows, "Row", "Rows", "Down"),
                    _ => return None,
                };
                format!("{} {way}", count("Move", n, one, many))
            }
            "hide-rows" | "hide-cols" => {
                let delete = self.menu_title(&id.replace("hide", "delete"))?;
                delete.replace("Delete", "Hide")
            }
            "show-rows" => "Show All Rows".into(),
            "show-cols" => "Show All Columns".into(),
            _ => return None,
        })
    }

    // The tables a table setting applies to: the selected ones, or the one being edited.
    fn styled_tables(&self) -> &[usize] {
        let p = self.project();
        if p.selected.is_empty() {
            std::slice::from_ref(&p.active.0)
        } else {
            &p.selected
        }
    }

    pub(super) fn checked(&self, id: &str) -> Option<bool> {
        let p = self.project();
        let cells = p.cells_selected() && p.active_visible();
        let (i, pos) = (p.active.0, p.cell());
        let words = p.words();
        let style = words.map_or_else(|| p.style(), |i| p.charts[i].style);
        let menu = matches!(style.format, Format::Menu(_));
        let format =
            |f| Some(cells && !menu && style.control.is_none() && p.results.format(i, pos) == f);
        let align = |a| {
            let cell = || view::alignment(style.align, &p.results.value(i, pos));
            let words = words.map(|_| style.align.unwrap_or(HAlign::Left));
            Some((cells || words.is_some()) && words.unwrap_or_else(cell) == a)
        };
        let styled = cells || words.is_some();
        match id {
            "show-references" => Some(self.references.enabled),
            "show-formulas" => Some(self.show_formulas),
            _ if let Some(scheme) = super::heatmap::Scheme::of(id) => Some(scheme == self.heatmap),
            "autocomplete" => Some(self.autocompleting),
            "spelling" => Some(self.spelling.on),
            "bold" => Some(styled && style.bold),
            "italic" => Some(styled && style.italic),
            "underline" => Some(styled && style.underline),
            "strike" => Some(styled && style.strike),
            "left" => align(HAlign::Left),
            "center" => align(HAlign::Center),
            "right" => align(HAlign::Right),
            "wrap" => Some(cells && style.wrap),
            "top" => Some(cells && style.valign == Some(VAlign::Top)),
            "middle" => Some(cells && matches!(style.valign, None | Some(VAlign::Middle))),
            "bottom" => Some(cells && style.valign == Some(VAlign::Bottom)),
            "auto" => format(Format::Auto),
            "number" => format(Format::Number),
            "currency" => Some(
                cells
                    && !menu
                    && formats::is(
                        p.results.format(i, pos),
                        &self.settings.values.currency_command(),
                    ),
            ),
            "usd" => format(Format::Currency),
            "percent" => format(Format::Percent),
            "date" => format(Format::Date),
            "text" => format(Format::Text),
            "checkbox" => format(Format::Checkbox),
            "rating" => format(Format::Rating),
            "slider" => Some(
                cells
                    && style
                        .control
                        .is_some_and(|c| c.kind() == crate::engine::NumericKind::Slider),
            ),
            "stepper" => Some(
                cells
                    && style
                        .control
                        .is_some_and(|c| c.kind() == crate::engine::NumericKind::Stepper),
            ),
            "fraction" => Some(cells && formats::is(p.results.format(i, pos), id)),
            "numerals" => Some(
                cells && crate::engine::numeral::Numeral::of(p.results.format(i, pos)).is_some(),
            ),
            "duration" => Some(cells && super::durations::of(p.results.format(i, pos)).is_some()),
            _ if id.starts_with("border:") => Some(self.border.checked(id)),
            "choices" => Some(cells && menu),
            #[cfg(target_os = "macos")]
            _ if live(id).is_some() => {
                Some(p.google.is_some() && live(id).is_some_and(|live| self.live_is(live)))
            }
            _ if let Some(size) = id.strip_prefix("size:") => {
                Some(styled && size.parse() == Ok(style.points()))
            }
            _ if id.starts_with("pattern:") => {
                Some(cells && formats::is(p.results.format(i, pos), id))
            }
            _ => {
                let (get, _) = setting(id)?;
                Some(p.chart.is_none() && self.styled_tables().iter().all(|&i| get(&p.tables[i])))
            }
        }
    }

    /// Every command that applies right now, for Quick Actions, and every table to go to.
    pub(super) fn actions(&self) -> Vec<Action> {
        let mut out = Vec::new();
        let mut add = |title: String, id: &'static str, keys: &str, menu: &'static str| {
            if id != "quick" && self.available(id) {
                let (id, title, keys) = (id.into(), title.into(), keycaps(keys));
                out.push(Action {
                    id,
                    title,
                    keys,
                    menu,
                });
            }
        };
        for &(menu, rows) in BAR {
            let named = |title: &str| match menu {
                "Insert" => format!("Add {title}"),
                _ => title.to_owned(),
            };
            for row in rows {
                match *row {
                    Do(title, id, keys) => {
                        let title = self.menu_title(id).unwrap_or_else(|| named(title));
                        add(title, id, keys, menu);
                    }
                    More(group, rows) => {
                        for row in rows {
                            if let Do(title, id, keys) = *row {
                                let direct = title.starts_with(group) || id.starts_with("stamp-");
                                let title = match direct {
                                    true => title.to_owned(),
                                    false => format!("{}: {title}", named(group)),
                                };
                                add(title, id, keys, menu);
                            }
                        }
                    }
                    Line => {}
                }
            }
        }
        out.extend(
            self.script_actions()
                .into_iter()
                .filter(|(_, enabled)| *enabled)
                .map(|(action, _)| action),
        );
        let p = self.project();
        for table in &p.tables {
            let title = format!("Go to {}", table.name).into();
            let id = format!("table:{}:{}", p.id, table.id).into();
            let menu = "Table";
            out.push(Action {
                id,
                title,
                keys: String::new(),
                menu,
            });
        }
        for i in 0..p.charts.len() {
            let chart = &p.charts[i];
            let kind = chart.object_kind();
            out.push(Action {
                id: format!("chart:{}:{}", p.id, chart.id).into(),
                title: format!("Go to {kind} “{}”", super::charts::title(self, i)).into(),
                keys: String::new(),
                menu: "Arrange",
            });
        }
        out
    }

    pub(super) fn available(&self, id: &str) -> bool {
        if self.script_guide.is_some() || self.templates.is_some() {
            return false;
        }
        if !self.project().mixed.is_empty() && id == "delete" && self.menus.text_focused {
            return false;
        }
        if matches!(id, "undo" | "redo")
            && self.history.agent_title(id == "redo").is_some()
            && (self.is_typing() || self.command_blocked() || self.link_draft || !self.settled())
        {
            return false;
        }
        if !self.project().mixed.is_empty()
            && !matches!(
                id,
                "undo"
                    | "redo"
                    | "fit"
                    | "sidebar"
                    | "inspector"
                    | "focus-inspector"
                    | "assistant"
                    | "help"
                    | "scripting-guide"
                    | "quick"
                    | "duplicate-canvas"
                    | "new"
                    | "new-template"
                    | "save-template"
                    | "copy"
                    | "cut"
                    | "paste"
                    | "duplicate"
                    | "delete"
                    | "delete-tables"
            )
        {
            return false;
        }
        if self.agents.visible {
            return false;
        }
        if id == "agents" {
            #[cfg(target_os = "macos")]
            if self.google.open {
                return false;
            }
            return self.settled()
                && !self.command_blocked()
                && !self.is_typing()
                && self.duplicates.is_none()
                && self.shortcuts.is_none();
        }
        if self.notices.panel.is_some() {
            return false;
        }
        if self.menus.text_focused && matches!(id, "delete" | "undo" | "redo") {
            return !self.pressing
                && !self.panning
                && self.resizing.is_none()
                && self.pull.is_none()
                && self.moving.is_none()
                && self.carrying.is_none()
                && self.slider_drag.is_none()
                && self.fading.is_none()
                && self.drag_origins.is_empty();
        }
        if id == "delete" && (self.is_typing() || self.renaming.is_some()) {
            return false;
        }
        if (self.menus.other_text && self.scripts.editor.is_none()
            || self.is_typing() && self.editing.is_none())
            && !while_typing(id)
            && !(self.typing_words() && styles(id))
            && !(self.wording.is_some() && super::layers::named(id))
            && !(id == "add-table"
                && matches!(
                    self.renaming,
                    Some(super::Rename::Table(_) | super::Rename::Project)
                )
                && self.name_error().is_none())
        {
            return false;
        }
        if id.starts_with("shape-") {
            return !self.command_blocked();
        }
        if self.locked_command(id) {
            return false;
        }
        if id.starts_with("script-") && (self.pressing || self.panning) {
            return false;
        }
        if self.scripts.editor.is_some() {
            if self.menu.is_some() {
                return false;
            }
            return match id {
                "script-new" | "script-edit" | "scripting-guide" => {
                    !self.scripts.running() && !self.scripts.choice
                }
                "script-copy" => true,
                "script-run" => {
                    cfg!(target_os = "macos")
                        && !self.scripts.running()
                        && !self.scripts.choice
                        && !self.script_deleted()
                        && self.script_name_error().is_none()
                }
                "script-stop" => self.scripts.running(),
                _ => false,
            };
        }
        #[cfg(target_os = "macos")]
        if self.google.open {
            return false;
        }
        let finding = matches!(id, "find-next" | "find-previous") && self.find.visible;
        // Choosing a command keeps a name that is being typed, as clicking elsewhere does.
        if self.shortcuts.is_some()
            || self.pressing
            || self.panning
            || self.command_blocked() && self.renaming.is_none() && !finding
        {
            return false;
        }
        let p = self.project();
        if matches!(id, "lock" | "unlock") {
            return self.can_lock(id == "lock");
        }
        if id.starts_with("script:") {
            return cfg!(target_os = "macos")
                && self.script_target(id).is_some()
                && !self.menus.text_focused
                && !self.sift.edited(p.id)
                && !self.is_typing()
                && self.renaming.is_none()
                && !self.scripts.choice
                && !self.history.grouped();
        }
        let cells = p.cells_selected() && p.active_visible();
        let mut tables = self.styled_tables().iter();
        let pivot = p.chart.is_none() && tables.any(|&i| p.tables[i].pivot.is_some());
        let whole = !p.cells_selected() && matches!(id, "delete" | "paste-style")
            || !p.mixed.is_empty() && matches!(id, "copy" | "cut" | "paste");
        if pivot && !whole && pivot::changes_cells(id) {
            return false;
        }
        match id {
            "share" => true,
            "save-template" => {
                !self.is_typing()
                    && self.renaming.is_none()
                    && self.chart_data.is_none()
                    && self.arriving.is_empty()
                    && !self.history.grouped()
            }
            "notices" => !self.notices.recent.is_empty(),
            _ if id.starts_with("border:") => cells,
            "script-new" => true,
            "script-edit" => !self.scripts.saved.is_empty(),
            "script-copy" | "script-run" | "script-stop" => false,
            "trim-text" | "upper-text" | "lower-text" | "title-text" => {
                cells && !self.is_typing() && self.renaming.is_none()
            }
            "formula-values" => {
                cells
                    && !self.is_typing()
                    && self.renaming.is_none()
                    && !self.link_draft
                    && self.chart_data.is_none()
                    && p.zoom >= super::layout::GRID_ZOOM
                    && !(0..p.tables.len()).any(|i| self.cut_from(i))
            }
            "join-space" | "join-comma" | "join-none" => {
                let taken = p.taken(true);
                cells
                    && !self.is_typing()
                    && self.renaming.is_none()
                    && p.tables[p.active.0]
                        .visible_cols()
                        .filter(|&c| !(p.tables[p.active.0].header_col && c == 0))
                        .filter(|&c| taken(c))
                        .nth(1)
                        .is_some()
            }
            "split-column" => {
                cells
                    && p.range().cols() == 1
                    && !p.several()
                    && !self.is_typing()
                    && self.renaming.is_none()
                    && !(p.tables[p.active.0].header_col && p.range().min.col == 0)
            }
            "paste-transposed" | "paste-formats" => {
                cells
                    && !self.is_typing()
                    && self.renaming.is_none()
                    && !self.pressing
                    && !self.panning
                    && (id != "paste-formats" || self.clip.is_some())
            }
            "more-decimals" | "fewer-decimals" => cells && p.decimal_cell().is_some(),
            "new" | "new-template" | "duplicate-canvas" | "rename-canvas" | "delete-canvas"
            | "google" | "find" | "find-replace" | "find-next" | "find-previous" | "gather"
            | "reset" | "sidebar" | "inspector" | "focus-inspector" | "assistant" | "quick"
            | "zoom-reset" | "fit" | "help" | "open" | "import" | "add-text" | "add-image"
            | "settings" | "add-plot" | "shortcuts" | "scripting-guide" => true,
            "autocomplete" | "spelling" | "spelling-next" => true,
            "next-error" | "previous-error" => {
                self.has_errors()
                    && !self.is_typing()
                    && self.renaming.is_none()
                    && !self.link_draft
                    && self.chart_data.is_none()
            }
            "show-references" => !self.is_typing() && self.renaming.is_none() && !self.link_draft,
            _ if id.starts_with("heatmap-") => {
                !self.is_typing()
                    && self.renaming.is_none()
                    && !self.link_draft
                    && self.chart_data.is_none()
                    && (id == "heatmap-off" || cells && !p.in_pivot())
            }
            "table-from-selection" => self.can_table_from_selection(),
            "show-formulas" | "find-notes" => {
                !self.is_typing()
                    && self.renaming.is_none()
                    && !self.link_draft
                    && self.chart_data.is_none()
            }
            "delete-duplicates" | "empty-rows" => {
                self.transpose_choice().is_some()
                    && !self.is_typing()
                    && !self.link_draft
                    && self.renaming.is_none()
                    && !self.pressing
                    && !self.panning
            }
            "transpose-table" => {
                self.transpose_choice().is_some()
                    && !self.is_typing()
                    && !self.link_draft
                    && self.renaming.is_none()
                    && !self.pressing
                    && !self.panning
            }
            "open-link" | "copy-link" => self.active_link().is_some(),
            "hide-rows" | "hide-cols" => p.can_hide(id == "hide-cols"),
            "show-rows" | "show-cols" => p.has_hidden(id == "show-cols"),
            "copy-style" => self.can_copy_style(),
            "even-cols" | "even-rows" => self
                .size_selection(id == "even-cols")
                .is_some_and(|(_, axes)| axes.len() > 1),
            _ if super::layers::named(id) => self.can_layer(id),
            "paste-style" => self.can_paste_style(),
            _ if styles(id) && p.words().is_some() => true,
            "export" => p.chart.is_none() && p.selected.len() < 2,
            "export-excel" | "export-excel-notes" | "export-canvas" => !p.tables.is_empty(),
            #[cfg(target_os = "macos")]
            "print" | "export-pdf" => true,
            #[cfg(target_os = "macos")]
            "google-add" => p.google_addable().is_some(),
            _ if id.starts_with("google-") => p.google.is_some(),
            "undo" => {
                self.field_draft() || self.history.can_undo() || self.images_to_stop().is_some()
            }
            "redo" => self.field_draft() || self.history.can_redo(),
            "zoom-in" => p.zoom < MAX_ZOOM,
            "zoom-out" => p.zoom > MIN_ZOOM,
            "add-table" => p.free_columns() >= self.settings.values.cols,
            "add-pivot" => self.pivotable().is_some(),
            "edit-caption" => {
                let tables = self.styled_tables();
                p.chart.is_none() && tables.len() == 1 && p.tables[tables[0]].show_caption
            }
            "plain-table" => p.chosen_pivot().is_some() && !self.is_typing(),
            "delete" => cells && p.zoom >= super::layout::GRID_ZOOM || !p.cells_selected(),
            "copy" | "cut" | "paste" if !p.mixed.is_empty() => !self.is_typing(),
            "delete-tables" => !p.selected.is_empty() || !p.mixed.is_empty(),
            "duplicate" => !p.cells_selected(),
            "fill-down" | "fill-right" => self.can_fill_selection(id == "fill-right"),
            _ if let Some(way) = Way::of(id) => self.can_autofill(way),
            "function" => cells && p.style().format != Format::Text,
            "stamp-date" | "stamp-time" | "stamp-both" => cells && self.can_stamp(),
            _ if id.starts_with("total-") => cells && !p.in_pivot(),
            "filter-clear" => p.cells_selected() && p.tables[p.active.0].filter.is_some(),
            "filter-more" => p.cells_selected(),
            _ if categories::named(id) => self.category_command_available(id),
            _ if id.starts_with("filter:") || id.starts_with("filter-more:") => p.cells_selected(),
            _ if id.starts_with("add-chart") => p.cells_selected() || p.selected.len() == 1,
            _ if id.starts_with("align-") => p.selected.len() >= 2,
            _ if id.starts_with("distribute-") => p.selected.len() >= 3,
            _ if setting(id).is_some() => p.chart.is_none(),
            _ => cells && p.restructuring(id).is_ok(),
        }
    }

    /// A size or number is being typed, which Undo takes back before it changes the canvas.
    fn field_draft(&self) -> bool {
        self.sizing.is_some()
            || self.number_draft.is_some()
            || matches!(
                self.renaming,
                Some(super::Rename::Axis(..) | super::Rename::AxisTitle(..))
            )
    }

    fn can_act(&mut self, id: &str, tx: &mut Tx) -> bool {
        self.refresh_text_focus(tx);
        if self.menus.text_focused && matches!(id, "delete" | "undo" | "redo") {
            return self.available(id);
        }
        if id.starts_with("total-") && (self.is_typing() || (tx.text_focused() && !tx.blur)) {
            return false;
        }
        if self.refuse_locked(self.locked_command(id), tx) {
            return false;
        }
        if !self.available(id) {
            if pivot::changes_cells(id) && self.is_fixed(tx) {
                return false;
            }
            let reason = self.project().restructuring(id).err();
            let message =
                reason.unwrap_or("This action isn’t available for the current selection.");
            self.refuse(message, tx);
            return false;
        }
        true
    }

    fn refresh_text_focus(&mut self, tx: &Tx) {
        use super::Place;
        let cell =
            [Place::Cell.key(), Place::Bar.key()].contains(&tx.focused().unwrap_or_default());
        self.menus.text_focused = tx.text_focused() && !tx.blur;
        self.menus.other_text = self.menus.text_focused
            && !cell
            && !(tx
                .focused()
                .is_some_and(|key| key.starts_with("filter-value-"))
                && self.editing.is_none()
                && !self.sift.edited(self.project().id))
            && !(tx
                .focused()
                .is_some_and(|key| key.starts_with("rule-value-"))
                && self.editing.is_none()
                && !self.draft.edited(self.project().id));
    }

    /// Runs one command, wherever it was chosen.
    pub(super) fn act(&mut self, id: &str, tx: &mut Tx) {
        if !self.can_act(id, tx) {
            return;
        }
        if self.menus.text_focused && matches!(id, "delete" | "undo" | "redo") {
            let mut ev = rune::KeyEvent::from(if id == "delete" {
                rune::Key::Delete
            } else {
                rune::Key::Command('z')
            });
            if id != "delete" {
                ev.mods.cmd = true;
                ev.mods.shift = id == "redo";
            }
            tx.send_key(ev);
            tx.instant();
            return;
        }
        // Keep a cell or name being typed before anything moves, except to look around.
        let looking = matches!(
            id,
            "function"
                | "share"
                | "open"
                | "export-canvas"
                | "sidebar"
                | "inspector"
                | "focus-inspector"
                | "assistant"
                | "gather"
                | "reset"
                | "fit"
                | "help"
                | "shortcuts"
                | "scripting-guide"
                | "show-references"
                | "spelling"
                | "show-formulas"
                | "settings"
                | "quick"
        ) || id.starts_with("heatmap-")
            || (matches!(id, "export-excel" | "export-excel-notes") && self.editing.is_some())
            || (self.typing_words() && styles(id))
            || (self.field_draft() && matches!(id, "undo" | "redo"))
            || super::layers::named(id);
        if !looking && !id.starts_with("zoom-") {
            if !self.finish_command(tx) || !self.can_act(id, tx) {
                return;
            }
        }
        self.notice = None;
        if let Some(script) = self.script_target(id) {
            self.edit_script(script, tx);
            #[cfg(target_os = "macos")]
            self.run_script(tx);
            return;
        }
        match id {
            "stamp-date" | "stamp-time" | "stamp-both" => self.insert_stamp(id, tx),
            "table-from-selection" => self.table_from_selection(None, tx),
            "share" => self.share_copy(tx),
            "lock" | "unlock" => self.lock(id == "lock", tx),
            "show-formulas" => self.toggle_formulas(tx),
            _ if let Some(scheme) = super::heatmap::Scheme::of(id) => self.show_heatmap(scheme, tx),
            "shape-rectangle" => self.add_shape(super::shapes::Kind::Rectangle, tx),
            "shape-rounded" => self.add_shape(super::shapes::Kind::RoundedRectangle, tx),
            "shape-oval" => self.add_shape(super::shapes::Kind::Oval, tx),
            "shape-line" => self.add_shape(super::shapes::Kind::Line, tx),
            "shape-arrow" => self.add_shape(super::shapes::Kind::Arrow, tx),
            "show-references" => {
                self.references.enabled = !self.references.enabled;
                self.say(if self.references.enabled {
                    "Formula references are shown. Colored outlines mark inputs; accent outlines mark formulas that use the selected cell."
                } else {
                    "Formula references are hidden."
                }.into(), tx);
                tx.instant();
            }
            "agents" => self.show_agents(tx),
            "script-new" => self.new_script(tx),
            "script-edit" => {
                if let Some(script) = self.scripts.saved.last() {
                    self.edit_script(script.id, tx);
                }
            }
            "script-copy" => self.copy_script(tx),
            #[cfg(target_os = "macos")]
            "script-run" => self.run_script(tx),
            #[cfg(target_os = "macos")]
            "script-stop" => self.stop_script(tx),
            "autocomplete" => self.toggle_completion(tx),
            "spelling" => self.toggle_spelling(tx),
            "spelling-next" => self.check_spelling(tx),
            "delete-duplicates" => self.show_duplicates(tx),
            "empty-rows" => self.show_empty_rows(tx),
            "split-column" => self.show_split(tx),
            "trim-text" | "upper-text" | "lower-text" | "title-text" => self.clean_text(id, tx),
            "formula-values" => self.convert_formula_values(tx),
            "join-space" | "join-comma" | "join-none" => self.join_columns(id, tx),
            "transpose-table" => self.transpose_table(tx),
            "paste-transposed" => self.paste_special(super::clipboard::Paste::Transposed, tx),
            "paste-formats" => self.paste_special(super::clipboard::Paste::Formats, tx),
            "open-link" | "copy-link" => self.link_action(id, tx),
            "undo" | "redo" => self.undo(id == "redo", tx),
            "new" => self.new_project(tx),
            "new-template" => self.show_templates(tx),
            "save-template" => self.save_template(tx),
            "duplicate-canvas" => self.canvas_action("duplicate", tx),
            "delete-canvas" => self.canvas_action("delete", tx),
            "rename-canvas" => {
                self.sidebar = true;
                self.rename_project(tx);
            }
            #[cfg(target_os = "macos")]
            "google" => self.google_open(tx),
            #[cfg(target_os = "macos")]
            "google-update" => self.google_update(tx),
            #[cfg(target_os = "macos")]
            "google-compare" => self.google_compare(&[], tx),
            #[cfg(target_os = "macos")]
            "google-add" => self.google_add(tx),
            #[cfg(target_os = "macos")]
            "google-live-off" | "google-live-updates" | "google-live-both" => {
                self.choose_live(live(id).unwrap_or_default(), tx);
            }
            #[cfg(target_os = "macos")]
            "google-visit" => {
                let url = self.google_address();
                let opened = url.is_some_and(|url| tx.open_url(&url).is_ok());
                self.notice = (!opened).then_some("Couldn’t open this spreadsheet.");
            }
            "find" | "find-replace" => self.show_find(id == "find-replace", tx),
            "find-notes" => self.find_notes(tx),
            "find-next" | "find-previous" => self.find_next(id == "find-previous", tx),
            "next-error" | "previous-error" => self.next_error(id == "previous-error", tx),
            "add-table" => self.add_table(tx),
            "add-pivot" => self.add_pivot(tx),
            "plain-table" => self.convert_pivot(tx),
            "add-chart" => self.add_chart(tx),
            "add-text" => self.add_text(tx),
            "add-image" => self.choose_images(tx),
            "even-cols" | "even-rows" => self.even_sizes(id == "even-cols", tx),
            "edit-caption" => {
                let i = self.styled_tables()[0];
                self.begin_caption(self.project().tables[i].id, tx);
            }
            "add-plot" => self.add_plot(tx),
            "copy-style" => self.copy_style(tx),
            "paste-style" => self.paste_style(tx),
            "add-chart-bar" => self.add_chart_of(ChartKind::Bar, tx),
            "add-chart-line" => self.add_chart_of(ChartKind::Line, tx),
            "add-chart-area" => self.add_chart_of(ChartKind::Area, tx),
            "add-chart-scatter" => self.add_chart_of(ChartKind::Scatter, tx),
            "add-chart-pie" => self.add_chart_of(ChartKind::Pie, tx),
            "add-chart-donut" => self.add_chart_of(ChartKind::Donut, tx),
            "function" => self.browse_functions(tx),
            _ if id.starts_with("total-") => self.insert_total(id, tx),
            "duplicate" => self.duplicate_objects(tx),
            "copy" | "cut" if !self.project().mixed.is_empty() => self.copy_mixed(id == "cut", tx),
            "paste" if !self.project().mixed.is_empty() => tx.request_paste(),
            "fill-down" | "fill-right" => self.fill_selection(id == "fill-right", tx),
            _ if let Some(way) = Way::of(id) => self.autofill(way, tx),
            "merge-cells" | "unmerge-cells" => self.merge_cells(id == "merge-cells", tx),
            "move-cols-left" | "move-cols-right" | "move-rows-up" | "move-rows-down" => {
                self.move_command(id, tx)
            }
            "delete-tables" => self.delete_tables(tx),
            "delete" if self.project().chart.is_some() => self.remove_chart(tx),
            "delete" if !self.project().selected.is_empty() => self.delete_tables(tx),
            "delete" => self.command("clear", tx),
            "gather" => self.gather(tx),
            _ if super::layers::named(id) => self.layer(id, tx),
            "reset" => {
                self.reset_layout();
                tx.instant();
            }
            "sidebar" => self.toggle_sidebar(tx),
            "inspector" => self.toggle_inspector(tx),
            #[cfg(target_os = "macos")]
            "assistant" => self.toggle_assistant(tx),
            "focus-inspector" => self.focus_inspector(tx),
            "highlight" => self.show_rules(tx),
            "filter-more" => self.show_filter(None, tx),
            "sort-more" => self.show_sort(tx),
            _ if categories::named(id) => self.category_command(id, tx),
            "note" => self.begin_note(tx),
            "quick" => self.show_quick(tx),
            "shortcuts" => {
                let focus = self.quick_focus.take().or_else(|| {
                    tx.focused()
                        .map(str::to_owned)
                        .or_else(|| self.editing.map(|place| place.key().into()))
                        .map(|key| (key, tx.focus_visible()))
                });
                self.shortcuts = Some(super::shortcuts::Panel::new(focus));
                tx.focus("shortcuts-search", false);
                tx.instant();
            }
            "scripting-guide" => self.show_script_guide(tx),
            "open" => self.choose_open(tx),
            "import" => self.choose_files(tx),
            "export" => self.export_table(tx),
            "export-excel" => self.export_excel(false, tx),
            "export-excel-notes" => self.export_excel(true, tx),
            #[cfg(target_os = "macos")]
            "print" | "export-pdf" => self.show_print(id == "print", tx),
            "export-canvas" => self.export_canvas(tx),
            "zoom-in" => self.zoom(Zoom::In, tx),
            "zoom-out" => self.zoom(Zoom::Out, tx),
            "zoom-reset" => self.zoom(Zoom::Actual, tx),
            "fit" => self.zoom(Zoom::Fit, tx),
            "help" => self.notice = tx.open_url(HELP).err().map(|_| "Couldn’t open Help."),
            "settings" => self.show_settings(tx),
            "numerals" => self.numeral(id, tx),
            "duration" => self.duration(id, tx),
            _ if id.starts_with("border:") => self.border(id, tx),
            _ if id.starts_with("duration:") => self.duration(id, tx),
            "custom-format" => self.begin_custom_format(tx),
            _ if id.starts_with("radix:") => self.numeral(id, tx),
            "notices" => self.recent_notices(tx),
            "wrap" | "top" | "middle" | "bottom" | "rating" | "fraction" => self.format(id, tx),
            "checkbox" => self.add_checkboxes(tx),
            "choices" => self.add_choices(tx),
            "stepper" => self.add_stepper(tx),
            "slider" => self.add_slider(tx),
            "bold" | "italic" | "underline" | "strike" | "bigger" | "smaller" | "left"
            | "center" | "right" | "auto" | "number" | "currency" | "usd" | "percent" | "date"
            | "text" | "more-decimals" | "fewer-decimals" | "clear-style" => self.format(id, tx),
            "row-above" | "row-below" | "col-left" | "col-right" | "delete-rows"
            | "delete-cols" | "fit-columns" | "fit-rows" | "sort-up" | "sort-down"
            | "hide-rows" | "hide-cols" | "show-rows" | "show-cols" | "filter-clear"
            | "paste-values" => self.command(id, tx),
            _ if id.starts_with("pattern:") || id.starts_with("size:") => self.format(id, tx),
            _ => {
                if let Some(action) = Arrange::named(id) {
                    self.project_mut().arrange_selected(action);
                } else if setting(id).is_some() {
                    self.toggle_setting(id);
                } else {
                    debug_assert!(false, "no command named {id}");
                }
                tx.instant();
            }
        }
    }

    pub(super) fn toggle_setting(&mut self, id: &str) {
        if !self.available(id) {
            return;
        }
        let Some((get, set)) = setting(id) else {
            return;
        };
        let tables = self.styled_tables().to_vec();
        let p = self.project_mut();
        let on = tables.iter().all(|&i| get(&p.tables[i]));
        let cut = |i: &usize| p.tables[*i].is_cut_by(&[(id, !on)]);
        if tables.iter().any(cut) {
            self.notice = Some(super::merges::HALF);
            return;
        }
        if id == "footer" {
            if let Err(why) = p.set_footers(&tables, !on) {
                self.notice = Some(why);
                return;
            }
        } else {
            for i in tables {
                set(&mut p.tables[i], !on);
            }
        }
        p.refresh();
    }
}

fn rows_enabled(menu: &PopupMenu) -> bool {
    menu.entries().iter().any(|entry| match entry {
        rune::PopupEntry::Item(item) => item.is_enabled(),
        rune::PopupEntry::Submenu { enabled, .. } => *enabled,
        _ => false,
    })
}

type Setting = (fn(&Table) -> bool, fn(&mut Table, bool));

/// The table options that are on or off.
pub(super) fn setting(id: &str) -> Option<Setting> {
    Some(match id {
        "header" => (|t| t.sheet.header, |t, on| t.sheet.header = on),
        "show-title" => (|t| t.show_title, |t, on| t.show_title = on),
        "show-caption" => (|t| t.show_caption, |t, on| t.show_caption = on),
        "header-col" => (|t| t.header_col, |t, on| t.header_col = on),
        "footer" => (|t| t.footer, |t, on| t.footer = on),
        "banded" => (|t| t.banded, |t, on| t.banded = on),
        "gridlines" => (|t| t.gridlines, |t, on| t.gridlines = on),
        "freeze-row" => (|t| t.freeze_row, |t, on| t.freeze_row = on),
        "freeze-col" => (|t| t.freeze_col, |t, on| t.freeze_col = on),
        _ => return None,
    })
}
