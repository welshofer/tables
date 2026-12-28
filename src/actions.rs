//! Commands from keys, menus and the toolbar, and moving around the grid.

use rune::{Key, KeyEvent, PopupItem, PopupMenu, Tx};

use crate::app::{App, Clip, Popover};
use crate::edit::Place;
use crate::engine::pattern::Pattern;
use crate::engine::sheet::Summary;
use crate::engine::{
    Cell, Format, HAlign, Pos, Rect, Sheet, Splice, Style, TEXT_SIZE, Tint, VAlign, Value, col_name, delimited,
    value,
};
use crate::grid;
use crate::store::Selection;

const BANDS: [(&str, &str, Option<Tint>); 5] = [
    ("bands-off", "Plain", None),
    ("bands-gray", "Graphite", Some(Tint::Gray)),
    ("bands-green", "Mint", Some(Tint::Green)),
    ("bands-blue", "Sky", Some(Tint::Blue)),
    ("bands-purple", "Lavender", Some(Tint::Purple)),
];

type StyleChange = Box<dyn Fn(&mut Style)>;

fn resized(points: u8) -> Option<u8> {
    Some(points.clamp(6, 96)).filter(|points| *points != TEXT_SIZE)
}

/// Decide once from the active cell, then apply the same change to the whole selection.
pub(crate) fn style_change(
    id: &str,
    active: Style,
    shown: impl FnOnce() -> String,
) -> Option<StyleChange> {
    let align = |a| move |st: &mut Style| st.align = (active.align != Some(a)).then_some(a);
    let format = |f| {
        move |st: &mut Style| {
            st.format = f;
            st.decimals = None;
        }
    };
    Some(match id {
        "clear-style" => Box::new(|st| *st = Style::default()),
        "bold" => Box::new(move |st| st.bold = !active.bold),
        "italic" => Box::new(move |st| st.italic = !active.italic),
        "underline" => Box::new(move |st| st.underline = !active.underline),
        "strike" => Box::new(move |st| st.strike = !active.strike),
        "bigger" => Box::new(|st| st.size = resized(st.points() + 1)),
        "smaller" => Box::new(|st| st.size = resized(st.points() - 1)),
        "left" => Box::new(align(HAlign::Left)),
        "center" => Box::new(align(HAlign::Center)),
        "right" => Box::new(align(HAlign::Right)),
        "wrap" => Box::new(move |st| st.wrap = !active.wrap),
        "top" | "middle" | "bottom" => {
            let at = match id {
                "top" => VAlign::Top,
                "middle" => VAlign::Middle,
                _ => VAlign::Bottom,
            };
            Box::new(move |st| st.valign = (active.valign != Some(at)).then_some(at))
        }
        "auto" => Box::new(format(Format::Auto)),
        "number" => Box::new(format(Format::Number)),
        "currency" => Box::new(format(Format::Currency)),
        "percent" => Box::new(format(Format::Percent)),
        "date" => Box::new(format(Format::Date)),
        "text" => Box::new(format(Format::Text)),
        "rating" => Box::new(format(Format::Rating)),
        "more-decimals" | "fewer-decimals" => {
            // Step from what the active cell shows now, including any inferred format.
            let places = shown()
                .split_once('.')
                .map_or(0, |(_, f)| f.bytes().take_while(u8::is_ascii_digit).count());
            let by = if id == "more-decimals" { 1 } else { -1 };
            let next = places.saturating_add_signed(by).min(10) as u8;
            Box::new(move |st| st.decimals = Some(next))
        }
        _ if let Some(size) = id.strip_prefix("size:") => {
            let size = resized(size.parse().ok()?);
            Box::new(move |st| st.size = size)
        }
        _ => {
            let own = Pattern::new(id.strip_prefix("pattern:")?);
            Box::new(format(Format::Custom(own)))
        }
    })
}

impl App {
    pub fn destination(&self) -> Option<Rect> {
        let reference = crate::engine::parse::address(&self.address.text)?;
        let mut r = reference.rect();
        let sheet = self.sheet();
        if reference.start.col.is_none() {
            r.max.col = sheet.cols() - 1;
        }
        if reference.start.row.is_none() {
            r.max.row = sheet.rows() - 1;
        }
        (r.max.col < sheet.cols() && r.max.row < sheet.rows()).then_some(r)
    }

    pub fn locate(&mut self, tx: &mut Tx) {
        let Some(r) = self.destination() else {
            tx.announce("Enter a cell or range in this table.", rune::LiveRegion::Assertive);
            return;
        };
        self.locating = false;
        self.tab_from = None;
        self.select(r.min, r.max);
        tx.blur();
        grid::reveal(self, r.min, tx);
    }

    pub fn select(&mut self, active: Pos, far: Pos) {
        self.grid_error = None;
        self.doc_mut().select(Selection { active, far });
        self.popover = None;
    }

    /// Moves the active cell, or the selection's far corner when extending.
    pub fn go(&mut self, step: (i32, i32), extend: bool, tx: &mut Tx) {
        let sel = self.sel();
        let to = grid::step(
            self.sheet(),
            if extend { sel.far } else { sel.active },
            step,
        );
        self.select(if extend { sel.active } else { to }, to);
        self.tab_from = None;
        grid::reveal(self, to, tx);
    }

    /// Jumps to the end of the run of filled cells, as Command-arrow does.
    fn jump(&mut self, step: (i32, i32), extend: bool, tx: &mut Tx) {
        let sel = self.sel();
        let sheet = self.sheet();
        let filled = |p: Pos| !sheet.input(p).is_empty();
        let mut p = if extend { sel.far } else { sel.active };
        if step.1 != 0 {
            p = sheet.jump_row(p, step.1 > 0);
        } else {
            let first = grid::step(sheet, p, step);
            let within = filled(p) && filled(first);
            p = first;
            loop {
                let next = grid::step(sheet, p, step);
                if next == p || (within && !filled(next)) || (!within && filled(p)) {
                    break;
                }
                p = next;
            }
        }
        self.tab_from = None;
        self.select(if extend { sel.active } else { p }, p);
        grid::reveal(self, p, tx);
    }

    /// After Return: down a row, back to where a run of Tabs began.
    pub fn next_row(&mut self, back: bool, tx: &mut Tx) {
        let from = self.tab_from.take();
        if let Some(col) = from.filter(|_| !back) {
            let row = self.sel().active.row;
            self.select(Pos::new(col, row), Pos::new(col, row));
        }
        self.go((0, if back { -1 } else { 1 }), false, tx);
    }

    pub fn next_col(&mut self, back: bool, tx: &mut Tx) {
        let from = self.tab_from.unwrap_or(self.sel().active.col);
        self.go((if back { -1 } else { 1 }, 0), false, tx);
        self.tab_from = Some(from);
    }

    /// Keys no text field took.
    pub fn key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        self.swipe.close();
        if matches!(self.popover, Some(Popover::Templates | Popover::Quick)) {
            if ev.key == Key::Escape {
                self.popover = None;
                tx.blur();
                return true;
            }
            return false;
        }
        let (shift, cmd) = (ev.mods.shift, ev.mods.cmd);
        if let Key::Command(c) = &ev.key {
            let id = match (c, shift) {
                ('n', false) => "new",
                ('n', true) => "templates",
                ('\\', _) => "sidebar",
                ('k', true) => "chart",
                ('k', false) => "quick",
                ('+' | '=', _) => "zoom-in",
                ('-', _) => "zoom-out",
                ('0', _) => "zoom-reset",
                ('l', false) => "go-to",
                ('f', false) => "find",
                ('s', false) => "save",
                ('g', false) => "find-next",
                ('g', true) => "find-previous",
                _ if tx.text_focused() => return false,
                ('z', false) => "undo",
                ('z', true) | ('y', _) => "redo",
                ('c', _) => "copy",
                ('x', _) => "cut",
                ('v', true) => "paste-values",
                ('b', _) => "bold",
                ('i', _) => "italic",
                ('d', _) => "fill-down",
                ('r', _) => "fill-right",
                ('a', true) => "select-data",
                ('a', false) => "select-all",
                _ => return false,
            };
            return self.command(id, tx);
        }
        if tx.text_focused() || self.editing.is_some() {
            return false;
        }
        if let Some(step) = grid::arrow(&ev.key) {
            if cmd {
                self.jump(step, shift, tx);
            } else {
                self.go(step, shift, tx);
            }
            return true;
        }
        let page = ((self.viewport[3] - grid::HEAD_H) / grid::ROW_H).max(2.0) as i32 - 1;
        match &ev.key {
            Key::Text(t) if !cmd && !ev.mods.ctrl && !t.chars().any(char::is_control) => {
                self.begin_edit(Place::Cell, Some(t), tx);
            }
            Key::Enter | Key::Function(2) => self.begin_edit(Place::Cell, None, tx),
            Key::Tab => self.next_col(shift, tx),
            Key::Backspace | Key::Delete => return self.command("clear", tx),
            Key::PageDown => self.go((0, page), shift, tx),
            Key::PageUp => self.go((0, -page), shift, tx),
            Key::Home => self.go((-(crate::engine::refs::MAX_COLS as i32), 0), shift, tx),
            Key::Escape if self.popover.is_some() => self.popover = None,
            Key::Escape if self.grid_error.is_some() => self.grid_error = None,
            Key::Escape if self.find.visible => self.find.hide(tx),
            Key::Escape if self.showing_deleted => self.showing_deleted = false,
            Key::Escape if self.chart_open => self.close_chart(),
            Key::Escape => self.clip = None,
            _ => return false,
        }
        true
    }

    /// Runs a named command. Menus, keys and the toolbar all come here.
    pub fn command(&mut self, id: &str, tx: &mut Tx) -> bool {
        self.popover = None;
        // These leave a cell being edited as it is.
        match id {
            "zoom-in" | "zoom-out" | "zoom-reset" => {
                self.zoom = match id {
                    "zoom-in" => (self.zoom + 10).min(120),
                    "zoom-out" => (self.zoom - 10).max(80),
                    _ => 100,
                };
                tx.instant();
                return true;
            }
            "sidebar" => {
                self.sidebar = !self.sidebar;
                return true;
            }
            "chart" => {
                if self.chart_open {
                    self.close_chart();
                } else {
                    self.chart_open = true;
                }
                return true;
            }
            "deleted" => {
                self.swipe.close();
                self.sidebar = true;
                self.showing_deleted = !self.showing_deleted && !self.deleted.is_empty();
                return true;
            }
            #[cfg(unix)]
            "agents" => {
                // The panel opens from the sidebar.
                self.sidebar = true;
                self.connect.look();
                self.popover = Some(Popover::Agents);
                return true;
            }
            "sum" | "average" | "count" | "min" | "max" if self.editing.is_none() => {
                self.total(id, tx);
                return true;
            }
            _ => self.commit(tx),
        }
        let shown = || self.calc.display(self.sheet(), self.sel().active);
        if let Some(change) = style_change(id, self.style(), shown) {
            self.restyle(tx, change);
            return true;
        }
        let r = self.sel().rect();
        let rows = |at, count| Splice {
            cols: false,
            at,
            count,
        };
        let cols = |at, count| Splice {
            cols: true,
            at,
            count,
        };
        let (w, h) = (i64::from(r.cols()), i64::from(r.rows()));
        match id {
            "new" => self.new_doc("", Default::default(), tx),
            "quick" => {
                self.quick = Default::default();
                self.popover = Some(Popover::Quick);
                tx.focus("quick-query", false);
            }
            "save" => self.settle(tx),
            "templates" => {
                self.settle(tx);
                self.popover = Some(Popover::Templates);
                tx.focus("template-budget", true);
            }
            "find" => self.find.show(tx),
            "find-next" | "find-previous" => self.find_next(id == "find-previous", tx),
            "go-to" => {
                self.address.clear();
                self.locating = true;
                tx.focus("address", false);
            }
            "undo" | "redo" => self.undo(tx, id == "redo"),
            "copy" | "cut" => self.copy(id == "cut", tx),
            "paste" => tx.request_paste(),
            "paste-values" => {
                let id = self.doc().id.clone();
                let sel = self.sel();
                tx.read_clipboard(move |s: &mut App, content, tx| {
                    if s.doc().id != id || s.sel() != sel || s.editing.is_some() {
                        tx.announce("Paste cancelled: selection changed.", rune::LiveRegion::Assertive);
                    } else if content.text().is_empty() {
                        tx.announce("No text to paste.", rune::LiveRegion::Assertive);
                    } else {
                        s.paste_block(content.text(), true, tx);
                    }
                });
            }
            "clear" => self.change(tx, |s| s.clear(r)),
            "select-all" | "select-data" | "select-rows" | "select-cols" => {
                let last = Pos::new(self.sheet().cols() - 1, self.sheet().rows() - 1);
                let first = Pos::new(0, 0);
                let (start, end) = match id {
                    "select-data" => {
                        let (cols, rows) = self.sheet().used();
                        (first, Pos::new(cols.saturating_sub(1), rows.saturating_sub(1)))
                    }
                    "select-rows" => (Pos::new(0, r.min.row), Pos::new(last.col, r.max.row)),
                    "select-cols" => (Pos::new(r.min.col, 0), Pos::new(r.max.col, last.row)),
                    _ => (first, last),
                };
                self.tab_from = None;
                self.select(start, end);
                if id == "select-data" {
                    grid::reveal(self, start, tx);
                }
            }
            "row-above" => self.change(tx, |s| s.splice(rows(r.min.row, h))),
            "row-below" => self.change(tx, |s| s.splice(rows(r.max.row + 1, h))),
            "col-left" => self.change(tx, |s| s.splice(cols(r.min.col, w))),
            "col-right" => self.change(tx, |s| s.splice(cols(r.max.col + 1, w))),
            "delete-rows" => {
                self.change(tx, |s| s.splice(rows(r.min.row, -h)));
                let active = self.sel().active;
                self.select(
                    Pos::new(active.col, r.min.row),
                    Pos::new(active.col, r.min.row),
                );
            }
            "delete-cols" => {
                self.change(tx, |s| s.splice(cols(r.min.col, -w)));
                let active = self.sel().active;
                self.select(
                    Pos::new(r.min.col, active.row),
                    Pos::new(r.min.col, active.row),
                );
            }
            "sort-up" | "sort-down" => self.sort(self.sel().active.col, id == "sort-down", tx),
            "header" => self.change(tx, |s| s.header = !s.header),
            "fit-columns" => grid::fit_columns(self, r.min.col..=r.max.col, tx),
            _ if id.starts_with("bands-") => {
                let Some((_, _, tint)) = BANDS.iter().find(|b| b.0 == id) else {
                    return false;
                };
                self.change(tx, |s| s.bands = *tint);
            }
            "fill-down" => self.fill_edge(true, tx),
            "fill-right" => self.fill_edge(false, tx),
            "copy-csv" | "copy-selection-csv" => {
                self.clip = None;
                tx.copy(self.csv(id == "copy-selection-csv"));
            }
            _ if id.starts_with("copy-stat-") => {
                if !copy_calculation(self.calc.summary(r), id, tx) {
                    return false;
                }
                self.clip = None;
            }
            #[cfg(not(target_arch = "wasm32"))]
            "import" => self.import(tx),
            #[cfg(target_os = "macos")]
            "google" => self.show_google(tx),
            #[cfg(target_os = "macos")]
            "open-google-link" | "copy-google-link" => {
                let Some(link) = &self.doc().google else { return false };
                let url = link.url();
                if id == "copy-google-link" {
                    self.clip = None;
                    tx.copy(url);
                } else {
                    let doc = self.doc().id.clone();
                    let message = "Couldn’t open Google Sheets in the browser.";
                    let result = tx.open_url_redacted_then(&url, move |s: &mut App, result, tx| {
                        if result.is_err() && s.doc().id == doc {
                            s.report_error(message, tx);
                        }
                    });
                    if result.is_err() {
                        self.report_error(message, tx);
                    }
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            "export" | "export-selection" | "export-chart" => self.export(id, tx),
            #[cfg(not(target_arch = "wasm32"))]
            "folder" => self.pick_place(id, tx),
            "duplicate" => {
                let id = self.doc().id.clone();
                self.duplicate_doc(&id, tx);
            }
            "delete" => {
                let id = self.doc().id.clone();
                self.delete_doc(&id, tx);
            }
            _ => match id.split_once(':').map(|(way, col)| (way, col.parse())) {
                Some((way @ ("sort-up" | "sort-down"), Ok(col))) => {
                    self.sort(col, way == "sort-down", tx);
                }
                _ => return false,
            },
        }
        true
    }

    /// The active cell's style, which the toolbar shows.
    pub fn style(&self) -> Style {
        self.sheet().style(self.sel().active)
    }

    pub fn shown_alignment(&self) -> Option<HAlign> {
        self.style().align.or_else(|| {
            self.calc.values().get(&self.sel().active).map(|c| match c.value {
                Value::Num(_) => HAlign::Right,
                Value::Bool(_) | Value::Err(_) => HAlign::Center,
                _ => HAlign::Left,
            })
        })
    }

    /// The active cell's format, including one a formula took from its inputs.
    pub fn shown_format(&self) -> Format {
        self.calc
            .values()
            .get(&self.sel().active)
            .map_or(self.style().format, |c| c.format)
    }

    pub fn restyle(&mut self, tx: &mut Tx, f: impl Fn(&mut Style)) {
        let r = self.sel().rect();
        self.change(tx, |s| s.restyle(r, f));
    }

    pub fn tint(&mut self, fill: bool, tint: Option<Tint>, tx: &mut Tx) {
        self.commit(tx);
        self.restyle(tx, move |st| {
            if fill {
                st.fill = tint
            } else {
                st.color = tint
            }
        });
        self.popover = None;
    }

    /// Sorts the selected rows by one of their columns, or the rows around a single cell.
    fn sort(&mut self, col: u32, descending: bool, tx: &mut Tx) {
        let sel = self.sel();
        let r = self.sheet().trim(sel.rect());
        let region = if r.rows() > 1 && r.cols() > 1 {
            self.sheet().sort_within(r)
        } else {
            self.sheet().sort_region(Pos::new(col, sel.active.row))
        };
        if let Some(region) = region {
            let values = self.calc.values().clone();
            self.change(tx, |s| s.sort(region, col, descending, &values));
        }
    }

    /// Copies the selection's first row or column over the rest of it, or into a single cell from
    /// its neighbour.
    fn fill_edge(&mut self, down: bool, tx: &mut Tx) {
        let r = self.sel().rect();
        let (src, dst) = if down {
            let top = if r.rows() == 1 {
                r.min.row.saturating_sub(1)
            } else {
                r.min.row
            };
            let row = |a, b| Rect::new(Pos::new(r.min.col, a), Pos::new(r.max.col, b));
            (row(top, top), row(top, r.max.row))
        } else {
            let left = if r.cols() == 1 {
                r.min.col.saturating_sub(1)
            } else {
                r.min.col
            };
            let col = |a, b| Rect::new(Pos::new(a, r.min.row), Pos::new(b, r.max.row));
            (col(left, left), col(left, r.max.col))
        };
        self.change(tx, |s| s.fill(src, dst));
    }

    /// Totals the selection beneath it, or starts a total of the numbers above the active cell.
    fn total(&mut self, id: &str, tx: &mut Tx) {
        let name = id.to_uppercase();
        let r = self.sheet().trim(self.sel().rect());
        let numbers = self.calc.summary(r).numbers;
        if !r.is_single() && numbers > 0 {
            let row = r.max.row + 1;
            if row >= crate::engine::refs::MAX_ROWS {
                return self.report_error("There’s no room for totals below this selection.", tx);
            }
            let cols: Vec<u32> = (r.min.col..=r.max.col)
                .filter(|c| {
                    self.calc
                        .summary(Rect::new(Pos::new(*c, r.min.row), Pos::new(*c, r.max.row)))
                        .numbers
                        > 0
                })
                .collect();
            for &col in &cols {
                let target = Pos::new(col, row);
                if !self.sheet().input(target).is_empty() {
                    return self.report_error("Totals need empty cells below the selection.", tx);
                }
                if self.sheet().style(target).format == Format::Text {
                    return self.report_error("Change the cells below from Plain Text first.", tx);
                }
            }
            self.change(tx, |s| {
                for col in &cols {
                    let above = Rect::new(Pos::new(*col, r.min.row), Pos::new(*col, r.max.row));
                    s.enter(Pos::new(*col, row), &format!("={name}({above})"));
                }
            });
            let to = Pos::new(cols[0], row);
            self.select(to, to);
            grid::reveal(self, to, tx);
            return;
        }
        let at = self.sel().active;
        let number = |row: u32| matches!(self.calc.value(Pos::new(at.col, row)), Value::Num(_));
        let mut top = at.row;
        while top > 0 && number(top - 1) {
            top -= 1;
        }
        if top < at.row {
            let above = Rect::new(Pos::new(at.col, top), Pos::new(at.col, at.row - 1));
            self.begin_edit(Place::Cell, Some(&format!("={name}({above})")), tx);
        } else {
            self.begin_edit(Place::Cell, Some(&format!("={name}(")), tx);
        }
    }

    fn copy(&mut self, cut: bool, tx: &mut Tx) {
        let rect = self.sheet().trim(self.sel().rect());
        let mut positions = self.sheet().filled(rect);
        let text = delimited::write_grid(rect, &mut positions, '\t', |p| {
            self.calc.display(self.sheet(), p)
        });
        let mut results = std::collections::BTreeMap::new();
        let cells = positions
            .into_iter()
            .map(|p| {
                let cell = self.sheet().cells()[&p].clone();
                if cell.is_formula() {
                    results.insert(p, self.calc.value(p));
                }
                (p, cell)
            })
            .collect();
        tx.copy(text.clone());
        self.clip = Some(Clip {
            text,
            doc: self.doc().id.clone(),
            rect,
            cells,
            results,
            cut,
        });
    }

    fn report_error(&mut self, message: &'static str, tx: &mut Tx) {
        self.grid_error = Some(message);
        tx.announce(message, rune::LiveRegion::Assertive);
    }

    fn paste_fits(&mut self, at: Pos, width: usize, height: usize, tx: &mut Tx) -> bool {
        use crate::engine::refs::{MAX_COLS, MAX_ROWS};

        if width <= (MAX_COLS - at.col) as usize && height <= (MAX_ROWS - at.row) as usize {
            return true;
        }
        self.report_error("Not enough room. Paste farther from the table’s edge.", tx);
        false
    }

    pub fn paste(&mut self, text: &str, tx: &mut Tx) {
        if matches!(self.popover, Some(Popover::Templates | Popover::Quick)) {
            return;
        }
        self.commit(tx);
        self.paste_block(text, false, tx);
    }

    fn paste_block(&mut self, text: &str, values_only: bool, tx: &mut Tx) {
        let at = self.sel().rect();
        // Line endings may come back changed from the system clipboard.
        let same = |a: &str, b: &str| {
            a.replace("\r\n", "\n").trim_end_matches('\n') == b.trim_end_matches('\n')
        };
        let clip = self.clip.take().filter(|c| same(text, &c.text));
        let landed = if let Some(c) = clip {
            let (w, h) = (c.rect.cols(), c.rect.rows());
            if !self.paste_fits(at.min, w as usize, h as usize, tx) {
                self.clip = Some(c);
                return;
            }
            // A copy repeats to fill a selection that is a multiple of its size.
            let dst = self.sheet().trim(at);
            let tiles = !c.cut && dst.cols().is_multiple_of(w) && dst.rows().is_multiple_of(h);
            let max = if tiles {
                dst.max
            } else {
                Pos::new(at.min.col + w - 1, at.min.row + h - 1)
            };
            let dst = Rect::new(at.min, max);
            let cut = !values_only && c.cut && c.doc == self.doc().id;
            let src = c.rect;
            if cut {
                let current = self.sheet().filled(src);
                if current.len() != c.cells.len()
                    || current.iter().any(|p| self.sheet().cell(*p) != c.cells.get(p))
                {
                    self.report_error("The cut cells changed. Cut them again to move them.", tx);
                    self.clip = Some(c);
                    return;
                }
            }
            self.change(tx, |s| {
                if cut {
                    for &p in c.cells.keys() {
                        s.put(p, Cell::default());
                    }
                }
                // A blank replaces content, but only where a cell already exists.
                if c.cells.len() < (w * h) as usize {
                    for p in s.filled(dst) {
                        let from = Pos::new(
                            src.min.col + (p.col - dst.min.col) % w,
                            src.min.row + (p.row - dst.min.row) % h,
                        );
                        if !c.cells.contains_key(&from) {
                            let mut blank = Cell::default();
                            if values_only {
                                blank.style = s.style(p);
                            }
                            s.put(p, blank);
                        }
                    }
                }
                for (from, p, source) in c.destinations(dst) {
                    let mut cell = source.clone();
                    if values_only {
                        let v = c.results.get(&from).cloned().unwrap_or_else(|| {
                            if cell.style.format == Format::Text && !cell.input.is_empty() {
                                Value::text(cell.input.clone())
                            } else {
                                value::parse_literal(&cell.input).0
                            }
                        });
                        s.put(p, constant(v, s, p));
                        continue;
                    }
                    if cell.is_formula() && !cut {
                        let (dcol, drow) = (
                            i64::from(p.col) - i64::from(from.col),
                            i64::from(p.row) - i64::from(from.row),
                        );
                        cell.input =
                            crate::engine::parse::shift_input(&cell.input, dcol, drow).into();
                    }
                    s.put(p, cell);
                }
            });
            if values_only || !c.cut {
                self.clip = Some(c);
            }
            dst
        } else {
            let rows = delimited::read(text, '\t');
            let w = rows.iter().map(Vec::len).max().unwrap_or(1);
            if !self.paste_fits(at.min, w, rows.len(), tx) {
                return;
            }
            let w = w as u32;
            // One copied value fills the whole selection.
            let single = rows.len() == 1 && w == 1;
            let dst = if single {
                self.sheet().trim(at)
            } else {
                Rect::new(
                    at.min,
                    Pos::new(at.min.col + w - 1, at.min.row + rows.len() as u32 - 1),
                )
            };
            self.change(tx, |s| {
                let mut enter = |p, input: &str| paste_input(s, p, input, values_only);
                if single {
                    dst.iter().for_each(|p| enter(p, &rows[0][0]));
                    return;
                }
                for (r, row) in rows.iter().enumerate() {
                    for (c, input) in row.iter().enumerate() {
                        enter(
                            Pos::new(dst.min.col + c as u32, dst.min.row + r as u32),
                            input,
                        );
                    }
                }
            });
            dst
        };
        self.select(landed.min, landed.max);
    }

    /// The table as shown, for other spreadsheets.
    fn csv(&self, selection: bool) -> String {
        if selection {
            let r = self.sheet().trim(self.sel().rect());
            return delimited::write_grid(r, &mut self.sheet().filled(r), ',', |p| {
                self.calc.display(self.sheet(), p)
            });
        }
        let (cols, rows) = self.sheet().used();
        let row = |r| {
            (0..cols)
                .map(|c| self.calc.display(self.sheet(), Pos::new(c, r)))
                .collect()
        };
        delimited::write((0..rows).map(row), ',')
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn import(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions {
            title: "Import CSV".into(),
            filters: vec![(
                "Tables".into(),
                vec!["csv".into(), "tsv".into(), "txt".into()],
            )],
            ..Default::default()
        };
        tx.open_file(options, |s: &mut Self, picked, tx| {
            let path = match picked {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(_) => return s.report_error("Couldn’t open the file picker.", tx),
            };
            let Ok(text) = std::fs::read(&path) else {
                return s.report_error("Couldn’t read the file. Check its permissions.", tx);
            };
            s.import_bytes(&path, &text, tx);
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn import_bytes(&mut self, path: &std::path::Path, bytes: &[u8], tx: &mut Tx) {
        let sep = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) {
            ','
        } else {
            '\t'
        };
        let rows = match delimited::file(bytes, sep) {
            Ok(rows) => rows,
            Err(message) => return self.report_error(message, tx),
        };
        let mut sheet = crate::engine::Sheet::default();
        for (r, row) in rows.iter().enumerate() {
            for (c, input) in row.iter().enumerate().filter(|(_, i)| !i.is_empty()) {
                sheet.enter(Pos::new(c as u32, r as u32), input);
            }
        }
        sheet.header = true;
        let title = path.file_stem().unwrap_or_default().to_string_lossy();
        self.new_doc(&title, sheet, tx);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn export(&mut self, id: &str, tx: &mut Tx) {
        let (title, suffix, contents) = match id {
            "export-chart" => match self.chart_svg() {
                Ok(svg) => ("Export Chart as SVG", " - Chart.svg", svg),
                Err(message) => return self.report_error(message, tx),
            },
            "export-selection" => ("Export Selection as CSV", " - Selection.csv", self.csv(true)),
            _ => ("Export CSV", ".csv", self.csv(false)),
        };
        let name = if self.doc().title.is_empty() {
            "Untitled"
        } else {
            &self.doc().title
        };
        let options = rune::FileDialogOptions {
            title: title.into(),
            file_name: Some(format!("{}{suffix}", name.replace(['/', ':'], "-"))),
            ..Default::default()
        };
        tx.save_file(options, move |s: &mut Self, picked, tx| {
            let path = match picked {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(_) => return s.report_error("Couldn’t open the save dialog.", tx),
            };
            if let Err(e) = std::fs::write(&path, contents) {
                s.grid_error = Some("Couldn’t save the file. Check the destination.");
                tx.announce(format!("Couldn’t export: {e}"), rune::LiveRegion::Assertive);
            }
        });
    }
}

impl Clip {
    pub fn destinations(&self, dst: Rect) -> impl Iterator<Item = (Pos, Pos, &Cell)> {
        let src = self.rect;
        self.cells.iter().flat_map(move |(&from, cell)| {
            let x = dst.min.col + (from.col - src.min.col);
            let y = dst.min.row + (from.row - src.min.row);
            (x..=dst.max.col).step_by(src.cols() as usize).flat_map(move |col| {
                (y..=dst.max.row)
                    .step_by(src.rows() as usize)
                    .map(move |row| (from, Pos::new(col, row), cell))
            })
        })
    }
}

pub(crate) fn paste_input(sheet: &mut Sheet, p: Pos, input: &str, values_only: bool) {
    if values_only && sheet.style(p).format != Format::Text {
        sheet.put(p, constant(value::parse_literal(input).0, sheet, p));
    } else {
        sheet.enter(p, input);
    }
}

/// The cell at a place with another value, which keeps its style and its note.
pub(crate) fn constant(v: Value, sheet: &Sheet, p: Pos) -> Cell {
    let mut cell = sheet.cell(p).cloned().unwrap_or_default();
    let style = cell.style;
    let input = match v {
        Value::Text(s) if style.format != Format::Text => value::literal_text(&s),
        Value::Num(n) => n.to_string(),
        Value::Err(error) if style.format != Format::Text => format!("={}", error.text()),
        _ => value::display(&v, Format::Auto, None),
    };
    cell.input = input.into();
    cell
}

/// Adds `(id, title)` pairs to a menu, with a separator at each empty id.
fn add(menu: PopupMenu, items: &[(&str, &str)]) -> PopupMenu {
    items.iter().fold(menu, |m, (id, title)| {
        if id.is_empty() {
            m.separator()
        } else {
            m.item(PopupItem::new(*id, *title))
        }
    })
}

/// Adds the sort commands, which ask for the column when several are selected.
fn add_sorts(menu: PopupMenu, app: &App) -> PopupMenu {
    let sheet = app.sheet();
    let r = sheet.trim(app.sel().rect());
    sort_items(menu, r, sheet, |p| app.calc.display(sheet, p))
}

fn sort_items(
    menu: PopupMenu,
    r: Rect,
    sheet: &Sheet,
    display: impl Fn(Pos) -> String,
) -> PopupMenu {
    let ways = [
        ("sort-up", "Sort Ascending"),
        ("sort-down", "Sort Descending"),
    ];
    if r.cols() == 1 {
        return add(menu, &ways);
    }
    ways.into_iter().fold(menu, |m, (id, title)| {
        let columns = (r.min.col..=r.max.col).map(|c| {
            let heading = Pos::new(c, 0);
            let mut name = format!("Column {}", col_name(c));
            if sheet.header && !sheet.input(heading).is_empty() {
                name = format!("{name} ({})", display(heading));
            }
            PopupItem::new(format!("{id}:{c}"), name)
        });
        m.submenu(format!("{title} By"), PopupMenu::new().items(columns))
    })
}

pub(crate) fn calculations(s: Summary, extended: bool) -> Vec<(&'static str, &'static str, String)> {
    let mut parts = Vec::new();
    let shown = |n: f64| value::display(&Value::num(n), s.format, None);
    if s.numbers > 1 && s.format != Format::Date {
        parts.push(("copy-stat-sum", "Sum", shown(s.sum)));
        let mean = s.sum / s.numbers as f64;
        let mean = if s.format == Format::Auto && mean.is_finite() {
            value::general(value::round_half_up(mean, 2), 12)
        } else {
            shown(mean)
        };
        parts.push(("copy-stat-average", "Average", mean));
    }
    if extended && s.numbers > 0 {
        parts.push(("copy-stat-min", "Minimum", shown(s.min)));
        parts.push(("copy-stat-max", "Maximum", shown(s.max)));
    }
    parts.push(("copy-stat-count", "Count", s.filled.to_string()));
    parts
}

pub(crate) fn copy_calculation(summary: Summary, id: &str, tx: &mut Tx) -> bool {
    let Some((_, name, result)) = calculations(summary, true)
        .into_iter()
        .find(|(key, _, _)| *key == id)
    else {
        return false;
    };
    tx.copy(result);
    tx.announce(format!("Copied {name}"), rune::LiveRegion::Polite);
    true
}

pub fn cell_menu(app: &App) -> PopupMenu {
    let sheet = app.sheet();
    let r = app.sel().rect();
    selection_menu(r, sheet.trim(r), sheet, app.calc.summary(r), |p| {
        app.calc.display(sheet, p)
    })
}

pub(crate) fn selection_menu(
    r: Rect,
    sort_range: Rect,
    sheet: &Sheet,
    summary: Summary,
    display: impl Fn(Pos) -> String,
) -> PopupMenu {
    let rows = if r.rows() == 1 {
        "Delete Row".into()
    } else {
        format!("Delete {} Rows", r.rows())
    };
    let cols = if r.cols() == 1 {
        "Delete Column".into()
    } else {
        format!("Delete {} Columns", r.cols())
    };
    let m = add(
        PopupMenu::new(),
        &[
            ("cut", "Cut"),
            ("copy", "Copy"),
            ("copy-selection-csv", "Copy Selection as CSV"),
            ("paste", "Paste"),
            ("paste-values", "Paste Values"),
            ("", ""),
            ("row-above", "Insert Row Above"),
            ("row-below", "Insert Row Below"),
            ("col-left", "Insert Column Before"),
            ("col-right", "Insert Column After"),
            ("fit-columns", "Fit Selected Columns"),
            ("", ""),
        ],
    );
    let m = if summary.filled < 2 {
        m
    } else {
        let items = calculations(summary, true).into_iter().map(|(id, label, result)| {
            PopupItem::new(id, format!("{label}: {result}"))
        });
        m.submenu("Copy Calculation", PopupMenu::new().items(items))
    };
    add(
        sort_items(m, sort_range, sheet, display),
        &[
            ("", ""),
            ("clear", "Clear Contents"),
            ("clear-style", "Clear Formatting"),
            ("delete-rows", &rows),
            ("delete-cols", &cols),
        ],
    )
}

pub(crate) fn format_menu(now: Format) -> PopupMenu {
    let item = |id: &str, title: &str, f: Format| PopupItem::new(id, title).checked(now.kind() == f);
    PopupMenu::new()
        .item(item("auto", "Automatic", Format::Auto))
        .item(item("number", "Number", Format::Number))
        .item(item("currency", "Currency", Format::Currency))
        .item(item("percent", "Percent", Format::Percent))
        .item(item("date", "Date", Format::Date))
        .item(item("text", "Plain Text", Format::Text))
        .separator()
        .item(PopupItem::new("more-decimals", "More Decimals"))
        .item(PopupItem::new("fewer-decimals", "Fewer Decimals"))
}

pub fn total_menu() -> PopupMenu {
    add(
        PopupMenu::new(),
        &[
            ("sum", "Sum"),
            ("average", "Average"),
            ("count", "Count"),
            ("min", "Minimum"),
            ("max", "Maximum"),
        ],
    )
}

pub fn more_menu(app: &App) -> PopupMenu {
    let bands = BANDS.map(|(id, label, tint)| {
        PopupItem::new(id, label).checked(tint == app.sheet().bands)
    });
    let alignment = [
        ("left", "Align Left", HAlign::Left),
        ("center", "Align Center", HAlign::Center),
        ("right", "Align Right", HAlign::Right),
    ]
    .map(|(id, label, align)| PopupItem::new(id, label).checked(app.shown_alignment() == Some(align)));
    let m = PopupMenu::new()
        .item(PopupItem::new("quick", "Quick Actions…"))
        .item(PopupItem::new("find", "Find in Table…"))
        .item(PopupItem::new("templates", "New from Template…"))
        .submenu("Alignment", PopupMenu::new().items(alignment))
        .submenu("Alternating Rows", PopupMenu::new().items(bands))
        .item(PopupItem::new("header", "Keep First Row in View").checked(app.sheet().header))
        .separator();
    let m = add_sorts(m, app).separator();
    #[cfg(target_os = "macos")]
    let m = if app.doc().google.is_some() {
        m.item(PopupItem::new("open-google-link", "Open in Google Sheets"))
            .item(PopupItem::new("copy-google-link", "Copy Google Sheets Link"))
            .separator()
    } else {
        m
    };
    #[cfg(target_os = "macos")]
    let m = m.item(PopupItem::new("google", "Open Google Sheet…"));
    #[cfg(not(target_arch = "wasm32"))]
    let m = m
        .item(PopupItem::new("import", "Import CSV…"))
        .item(PopupItem::new("export-selection", "Export Selection as CSV…"))
        .item(PopupItem::new("export-chart", "Export Chart as SVG…"))
        .item(PopupItem::new("export", "Export CSV…"));
    m.item(PopupItem::new("copy-csv", "Copy Table as CSV"))
        .separator()
        .item(PopupItem::new("duplicate", "Duplicate Table"))
        .item(PopupItem::new("delete", "Delete Table").destructive(true))
}
