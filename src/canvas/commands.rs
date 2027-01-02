//! Pointer selection, formula picking and the same selection menu as the grid.

use super::view::{GUTTER, HEAD};
use super::{Canvas, Project, Table, categories, formats, names, pivot};
use crate::quick::{Action, Quick};
use crate::{
    actions,
    edit::Place,
    engine::{Format, Pos, Rect, Style, Value, value},
};
use rune::{Drag, Phase, PopupAnchor, PopupEntry, PopupItem, PopupMenu, Tx};

/// The commands for columns and for rows, in the order that menus have them.
const COLUMNS: [&str; 9] = [
    "col-left",
    "col-right",
    "move-cols-left",
    "move-cols-right",
    "delete-cols",
    "hide-cols",
    "show-cols",
    "fit-columns",
    "freeze-col",
];
const ROWS: [&str; 9] = [
    "row-above",
    "row-below",
    "move-rows-up",
    "move-rows-down",
    "delete-rows",
    "hide-rows",
    "show-rows",
    "fit-rows",
    "freeze-row",
];

fn group_menu(menu: PopupMenu, cols: bool) -> PopupMenu {
    let primary = if cols { COLUMNS } else { ROWS };
    let cells = [
        "cut",
        "copy",
        "copy-selection-csv",
        "paste",
        "paste-values",
        "clear",
        "clear-style",
        "unmerge-cells",
        "note",
        "delete-notes",
    ];
    let mut first = Vec::new();
    let mut rest = Vec::new();
    let mut edit = PopupMenu::new();
    let mut options = PopupMenu::new();
    for entry in menu.entries {
        match entry {
            PopupEntry::Separator => {}
            PopupEntry::Item(item) if primary.contains(&item.id.as_str()) => first.push(item),
            PopupEntry::Item(item) if cells.contains(&item.id.as_str()) => edit = edit.item(item),
            PopupEntry::Item(item) if [COLUMNS, ROWS].concat().contains(&item.id.as_str()) => {
                options = options.item(item)
            }
            PopupEntry::Submenu { title, menu, .. } if title == "Table Options" => {
                options.entries.extend(menu.entries);
            }
            PopupEntry::Submenu { title, menu, .. } if title == "Copy Calculation" => {
                edit = edit.submenu(title, menu);
            }
            entry => rest.push(entry),
        }
    }
    let mut menu = PopupMenu::new();
    for id in primary {
        if let Some(i) = first.iter().position(|item| item.id == id) {
            menu = menu.item(first.remove(i));
        }
    }
    menu = menu.separator();
    menu.entries.extend(rest);
    menu.separator()
        .submenu("Table Options", options)
        .submenu("Edit Cells", edit)
}

/// Where one can go to: the name of a table, its columns and which of its rows are shown.
struct Spot {
    name: String,
    cols: Vec<u32>,
    shown: Vec<bool>,
}

/// The table and the cells `B12`, `B2:D5` or `Summary::C4` stands for, without hidden rows.
fn located(address: &str, spots: &[Spot], here: usize) -> Option<(usize, Rect)> {
    let input = format!("={address}");
    let [found] = &names::references(&input)[..] else {
        return None;
    };
    let i = match &found.name {
        Some(name) => spots.iter().position(|t| names::same(&t.name, name))?,
        None => here,
    };
    let (table, r) = (&spots[i], found.reference.rect());
    let mut rows = (r.min.row..=r.max.row.min(table.shown.len() as u32 - 1))
        .filter(|&row| table.shown[row as usize]);
    let cols = table.cols.iter().copied();
    let mut cols = cols.filter(|c| (r.min.col..=r.max.col).contains(c));
    let (first, left) = (rows.next()?, cols.next()?);
    let last = Pos::new(
        cols.next_back().unwrap_or(left),
        rows.next_back().unwrap_or(first),
    );
    let there = found.span == (1..input.len());
    there.then(|| (i, Rect::new(Pos::new(left, first), last)))
}

#[derive(Clone, Copy)]
pub(super) enum Target {
    Cell(Pos),
    Row(u32),
    Column(u32),
    All,
}

/// A click or drag on a cell or heading, or a press by VoiceOver, which has no pointer.
#[derive(Clone, Copy)]
pub(super) struct Press {
    pub(super) phase: Phase,
    pub(super) at: Option<[f32; 2]>,
    pub(super) clicks: u32,
    pub(super) shift: bool,
    pub(super) cmd: bool,
    pub(super) cancelled: bool,
}

impl From<&mut Drag> for Press {
    fn from(d: &mut Drag) -> Self {
        d.data = d.data.max(d.dx.hypot(d.dy));
        Self {
            phase: d.phase,
            // A size edit may have changed the bounds of the cell that was clicked.
            at: (d.data > super::layout::DRAG_THRESHOLD).then_some([d.x, d.y]),
            clicks: d.clicks,
            shift: d.press_mods.shift,
            cmd: d.press_mods.cmd,
            cancelled: d.cancelled(),
        }
    }
}

impl Target {
    fn far(self, start: Pos, end: Pos) -> Option<Pos> {
        (start != end || matches!(self, Self::Column(_) | Self::All)).then_some(end)
    }

    /// The same cell or row once rows may have moved `since` then.
    fn followed(self, p: &Project, i: usize, since: usize) -> Self {
        match self {
            Self::Cell(at) => Self::Cell(p.followed(i, at, since)),
            Self::Row(row) => Self::Row(p.followed(i, Pos::new(0, row), since).row),
            other => other,
        }
    }

    // Drag coordinates are local to the originally pressed cell or header.
    pub(super) fn endpoints(self, t: &Table, pan: [f32; 2], drag: Option<[f32; 2]>) -> (Pos, Pos) {
        let last = Pos::new(t.cols - 1, t.rows - 1);
        let [dx, dy] = t.pinned(pan);
        let col = |c| {
            let Some([x, _]) = drag else { return c };
            let at = if c == 0 { dx } else { t.x(c) } + x;
            // Only the very first column can be frozen, and it may be hidden.
            match t.col_visible(0) && at < dx + t.width(0) {
                true => 0,
                false => t.column_at(at),
            }
        };
        let row = |r: u32| {
            let Some([_, y]) = drag else { return r };
            let at = if r == 0 { dy } else { t.y(r) } + y;
            match t.row_visible(0) && at < dy + t.height(0) {
                true => 0,
                false => t.row_at(at),
            }
        };
        let (start, end) = match self {
            Self::Cell(p) => (p, Pos::new(col(p.col), row(p.row))),
            Self::Column(c) => (Pos::new(c, t.first_row()), Pos::new(col(c), last.row)),
            Self::Row(r) => (Pos::new(t.first_col(), r), Pos::new(last.col, row(r))),
            Self::All => (t.first_cell(), last),
        };
        (t.clamp(start), t.clamp(end))
    }

    /// The same, by the first cell of a merged one. Within that, both ends are one cell.
    fn reached(self, t: &Table, pan: [f32; 2], drag: Option<[f32; 2]>) -> (Pos, Pos) {
        let (start, end) = self.endpoints(t, pan, drag);
        match (self, t.area(start)) {
            (Self::Cell(_), area) if area.contains(end) => (area.min, area.min),
            (Self::Cell(_), area) => (area.min, end),
            _ => (start, end),
        }
    }

    fn is_heading(self) -> bool {
        !matches!(self, Self::Cell(_))
    }

    /// The number of a column or row by its heading, and whether it is a column.
    pub(super) fn heading(self) -> Option<(bool, u32)> {
        match self {
            Self::Column(col) => Some((true, col)),
            Self::Row(row) => Some((false, row)),
            _ => None,
        }
    }
}

impl Canvas {
    pub(super) fn convert_formula_values(&mut self, tx: &mut Tx) {
        let p = self.project();
        let i = p.active.0;
        let table = &p.tables[i];
        let mut changes = Vec::new();
        let mut skipped = 0;
        // Capture all results before changing any input, including volatile dependencies.
        for at in p.picked() {
            let Some(cell) = table.sheet.cell(at).filter(|c| c.is_formula()) else {
                continue;
            };
            if !table.visible(at) {
                continue;
            }
            let value = p.results.value(i, at);
            if !table.area(at).is_single()
                || !p.results.area(i, at).is_single()
                || cell.style.control.is_some()
                || super::controls::known(cell.style.format)
                || p.results.link(i, at).is_some()
                || matches!(value, Value::Empty | Value::Err(_) | Value::Spark(_))
            {
                skipped += 1;
                continue;
            }
            let mut fixed = actions::constant(value.clone(), &table.sheet, at);
            if fixed.style.format == Format::Auto && matches!(value, Value::Num(_)) {
                fixed.style.format = p.results.format(i, at);
            }
            if fixed.style.format == Format::Text
                || fixed.is_formula()
                || value::parse_literal(&fixed.input).0 != value
            {
                skipped += 1;
                continue;
            }
            changes.push((at, fixed));
        }
        let n = changes.len();
        if n > 0 {
            self.history.name = Some("Convert Formulas to Values".into());
            let p = self.project_mut();
            for (at, cell) in changes {
                p.tables[i].sheet.put(at, cell);
            }
            p.recalculate();
            let at = p.cell();
            self.keep_in_view(i, at);
        }
        let message = match (n, skipped) {
            (0, 0) => "No visible formulas selected.".into(),
            (0, _) => "No selected formulas can be converted to single values.".into(),
            (_, 0) => format!("Converted {} to values.", super::count(n, "formula")),
            _ => format!(
                "Converted {} to values. Skipped {skipped}.",
                super::count(n, "formula")
            ),
        };
        self.say(message, tx);
        tx.instant();
    }

    pub(super) fn can_stamp(&self) -> bool {
        let p = self.project();
        let (i, at) = p.active;
        let t = &p.tables[i];
        let style = t.sheet.style(at);
        !self.is_typing()
            && !self.link_draft
            && self.renaming.is_none()
            && self.chart_data.is_none()
            && p.zoom >= super::layout::GRID_ZOOM
            && !p.by_heading()
            && p.one_cell()
            && t.area(at).is_single()
            && t.sheet.input(at).is_empty()
            && p.results.area(i, at).is_single()
            && style.format != Format::Text
            && style.control.is_none()
            && !super::controls::known(style.format)
    }

    pub(super) fn insert_stamp(&mut self, id: &str, tx: &mut Tx) {
        use crate::engine::pattern::Pattern;
        let now = super::rules::dates::now();
        let day = now.floor();
        // Recover the clock's milliseconds before dropping the fractional second.
        let seconds = (now.fract() * 86_400_000.0).round() as u32 / 1_000;
        let time = f64::from(seconds) / 86_400.0;
        let (serial, format, action) = match id {
            "stamp-date" => (day, Format::Date, "Insert Current Date"),
            "stamp-time" => (
                time,
                Format::Custom(Pattern::new("hh:mm:ss")),
                "Insert Current Time",
            ),
            "stamp-both" => (
                day + time,
                Format::Custom(Pattern::new("m/d/yy h:mm:ss")),
                "Insert Timestamp",
            ),
            _ => unreachable!(),
        };
        self.history.name = Some(action.into());
        let p = self.project_mut();
        let (i, at) = p.active;
        let t = &mut p.tables[i];
        let fresh = t.before_entry([at.row]);
        let mut cell = t.sheet.cell(at).cloned().unwrap_or_default();
        cell.input = serial.to_string().into();
        cell.style.format = format;
        cell.style.decimals = None;
        cell.style.control = None;
        if id == "stamp-both" && !t.sheet.widths().contains_key(&at.col) {
            // Leave room for two-digit months and hours in later entries, too.
            let width = crate::theme::styled_width("12/31/99 23:59:59", &cell.style) + 22.0;
            if width > t.sheet.width(at.col) {
                t.sheet.set_width(at.col, width);
            }
        }
        t.sheet.put(at, cell);
        t.after_entry(fresh, |pos| pos == at);
        p.recalculate();
        tx.instant();
    }

    pub(super) fn show_quick(&mut self, tx: &mut Tx) {
        self.quick_focus = tx
            .focused()
            .map(str::to_owned)
            .or_else(|| self.editing.map(|place| place.key().into()))
            .map(|key| (key, tx.focus_visible()));
        let (spots, here) = (self.spots(), self.project().active.0);
        let go = move |typed: &str| {
            located(typed, &spots, here).map(|_| Action {
                title: format!("Go to {typed}").into(),
                id: format!("go:{typed}").into(),
                ..Action::default()
            })
        };
        let mut actions = self.actions();
        if self.is_typing() || self.renaming.is_some() || tx.text_focused() {
            actions.retain(|a| !matches!(a.id.as_ref(), "delete" | "undo" | "redo"));
        }
        let quick = Quick::new(actions, Box::new(go));
        #[cfg(target_os = "macos")]
        let quick = quick.or_else(Box::new(|words: &str| {
            // One word is a command that isn't there right now, or a place.
            let asks = words.split_whitespace().nth(1).is_some() && !words.contains("::");
            asks.then(|| Action {
                title: format!("Ask the Assistant: “{words}”").into(),
                id: format!("ask:{words}").into(),
                ..Action::default()
            })
        }));
        self.quick = Some(quick);
        tx.focus("quick-query", false);
    }

    pub(super) fn quick_action(&mut self, id: Option<&str>, tx: &mut Tx) {
        self.quick = None;
        let Some(id) = id else {
            if let Some((key, ring)) = self.quick_focus.take() {
                tx.focus(key, ring);
            }
            tx.instant();
            return;
        };
        if id.starts_with("total-") || id.starts_with("script:") {
            tx.blur();
        }
        match id.split_once(':') {
            Some(("go", address)) => self.go_to_place(address, tx),
            #[cfg(target_os = "macos")]
            Some(("ask", words)) => self.ask_assistant(words.into(), tx),
            Some((kind @ ("table" | "chart"), ids)) => {
                let ids = ids
                    .split_once(':')
                    .and_then(|(p, i)| Some((p.parse().ok()?, i.parse().ok()?)));
                if let Some((project, object)) = ids {
                    self.open_object(project, object, kind == "chart", tx);
                }
            }
            _ => {
                if !super::menus::while_typing(id) && !self.finish_command(tx) {
                    self.quick_focus = None;
                    return;
                }
                self.act(id, tx);
            }
        }
        self.quick_focus = None;
    }

    pub(super) fn reading_panel(&self) -> bool {
        self.quick.is_some()
            || self.shortcuts.is_some()
            || self.script_guide.is_some()
            || self.settings.panel.is_some()
    }

    fn spots(&self) -> Vec<Spot> {
        let spot = |t: &Table| Spot {
            name: t.name.clone(),
            cols: t.visible_cols().collect(),
            shown: (0..t.rows).map(|row| t.row_visible(row)).collect(),
        };
        self.project().tables.iter().map(spot).collect()
    }

    fn go_to_place(&mut self, address: &str, tx: &mut Tx) {
        if !self.finish_command(tx) {
            return;
        }
        let here = self.project().active.0;
        let Some((i, range)) = located(address, &self.spots(), here) else {
            self.notice = Some("This cell isn’t there any more.");
            return;
        };
        self.jump_table(i, tx);
        let p = self.project_mut();
        p.selected.clear();
        (p.active, p.far) = ((i, range.min), (!range.is_single()).then_some(range.max));
        p.keep_heading(false);
        self.reveal_cell(i, range.min);
        self.changed();
    }

    pub(super) fn pointer(&mut self, i: usize, target: Target, d: Press, tx: &mut Tx) {
        if d.phase == Phase::Down {
            self.displaced = false;
            self.choosing = None;
            self.notice = None;
            if !self.pressing {
                self.end_custom_format(true, tx);
                self.end_size(true, tx);
                self.end_number_field(true, tx);
            }
        }
        self.pressing = d.phase != Phase::Up && !d.cancelled;
        if self.displaced {
            return;
        }
        let p = self.project();
        let (start, end) = target.reached(&p.tables[i], p.pan.get(), d.at);
        let pressed = match target {
            Target::Cell(_) => Target::Cell(start),
            heading => heading,
        };
        if self.link_pointer(i, pressed, d, tx) {
            return;
        }
        if d.cancelled || d.phase == Phase::Move {
            self.drilling = None;
        }
        if self.drilling.is_some() {
            if d.phase == Phase::Up {
                let was = self.drilling.take().unwrap();
                if !d.cancelled {
                    self.show_source(was, tx);
                }
            }
            return;
        }
        // One merged cell is named by its first. Among others, all of it is meant.
        let merges = &self.project().tables[i].merges;
        let mut picked = Rect::new(start, end);
        if !target.is_heading() && start != end {
            picked = merges.grown(picked);
        }
        if self.pick_chart_data(i, picked, d, tx) {
            return;
        }
        if d.phase == Phase::Down {
            self.end_rename(true);
            let (a, b) = self.input.range();
            let before = self.input.text[..a].trim_end();
            if self.editing.is_some()
                && before.starts_with('=')
                && before.ends_with(|c: char| "=+-*/^&(,;<>".contains(c))
            {
                self.picking = Some((i, Rect::cell(start), a));
                self.input.set_selection(a, b);
            } else {
                if self.editing.is_some()
                    && d.clicks == 2
                    && self.project().tables[i].pivot.is_some()
                {
                    return;
                }
                let since = self.project().shifts.len();
                self.finish(true, tx);
                self.displaced = self.project().shifts.len() > since;
                let target = target.followed(self.project(), i, since);
                tx.blur();
                self.raise(i);
                self.choosing = self.chooses(i, target, &d);
                let p = self.project_mut();
                p.selected.clear();
                // What was typed may have left a pivot table with fewer rows.
                let (start, end) = target.reached(&p.tables[i], p.pan.get(), d.at);
                if self.choosing.is_some() {
                    return self.go_on_choosing(end, &d);
                }
                let p = self.project_mut();
                let at = if d.shift && p.active.0 == i {
                    match target {
                        Target::Row(_) => Pos::new(start.col, p.active.1.row),
                        Target::Column(_) => Pos::new(p.active.1.col, start.row),
                        Target::Cell(_) => p.active.1,
                        Target::All => start,
                    }
                } else {
                    start
                };
                p.active = (i, at);
                p.far = target.far(at, end);
                p.keep_heading(target.is_heading());
                if d.clicks == 2 && matches!(target, Target::Cell(_)) {
                    if let Some(was) = self.source_target(i, start) {
                        self.drilling = Some(was);
                    } else {
                        self.begin(Place::Cell, None, tx);
                    }
                }
                return;
            }
        }
        let project = &mut self.projects[self.current];
        let (Some(place), Some((_, range, at))) = (self.editing, &mut self.picking) else {
            if self.choosing.is_some() {
                self.go_on_choosing(end, &d);
            } else if self.editing.is_none() {
                project.far = target.far(project.active.1, end).filter(|_| !d.cancelled);
                project.keep_heading(target.is_heading());
                if d.phase == Phase::Up {
                    self.changed();
                }
            }
            return;
        };
        *range = picked;
        let reference = if i == project.active.0 {
            range.to_string()
        } else {
            format!("{}{range}", names::qualifier(&project.tables[i].name))
        };
        self.input.set_selection(*at, self.input.range().1);
        self.input.insert(&reference);
        tx.focus(place.key(), false);
        if d.phase == Phase::Up {
            self.picking = None;
        }
    }

    pub(super) fn heading_menu(&mut self, i: usize, target: Target, tx: &mut Tx) {
        self.project_mut().leave_overview();
        tx.instant();
        let name = match target {
            Target::Column(c) => format!("col-{c}"),
            Target::Row(r) => format!("row-{r}"),
            Target::Cell(at) => at.to_string(),
            Target::All => "corner".into(),
        };
        let key = format!("table-{i}-{name}");
        tx.read_elements(move |s: &mut Canvas, elements, tx| {
            let shown = elements.iter().any(|e| {
                e.key.as_deref() == Some(&key) && e.visible[2] > 0.0 && e.visible[3] > 0.0
            });
            if !shown {
                let t = &s.project().tables[i];
                let at = target.endpoints(t, s.project().pan.get(), None).0;
                s.reveal_cell(i, at);
                let mut pan = s.project().pan.get();
                match target {
                    Target::Column(_) => pan[1] += HEAD,
                    Target::Row(_) => pan[0] += GUTTER,
                    _ => {}
                }
                s.project().pan_to(pan);
            }
            s.context_menu(i, target, key, tx);
        });
    }

    pub(super) fn context_menu(
        &mut self,
        i: usize,
        target: Target,
        at: impl Into<PopupAnchor>,
        tx: &mut Tx,
    ) {
        if self.moving.is_some() || self.carrying.is_some() {
            return;
        }
        self.deselect_chart(tx);
        self.end_rename(true);
        let since = self.project().shifts.len();
        self.finish(true, tx);
        let target = target.followed(self.project(), i, since);
        self.raise(i);
        self.notice = None;
        let p = self.project_mut();
        let (start, end) = target.reached(&p.tables[i], p.pan.get(), None);
        let has = |at| p.active.0 == i && p.ranges().iter().any(|r| r.contains(at));
        let kept = match target {
            Target::Column(_) => has(start) && p.whole()[0],
            Target::Row(_) => has(start) && p.whole()[1],
            _ => has(start) && has(end),
        };
        if !p.selected.is_empty() || !kept {
            p.active = (i, start);
            p.far = target.far(start, end);
            p.keep_heading(target.is_heading());
        }
        p.selected.clear();
        let r = p.structure_range();
        let menu = actions::selection_menu(r, r, &p.tables[i].sheet, p.summary(), |pos| {
            p.results.display(i, pos)
        });
        let menu = p.filter_menu(menu, target);
        let link = match target {
            Target::Cell(_) => p.link_at(i, start),
            _ => None,
        };
        let menu = if link.is_some() {
            menu.separator()
                .item(PopupItem::new("open-link", "Open Link"))
                .item(PopupItem::new("copy-link", "Copy Link"))
        } else {
            menu
        };
        if p.in_pivot() {
            let source = match target {
                Target::Cell(at) => self.source_target(i, at),
                _ => None,
            };
            let mut menu = pivot::options::allowed(&menu);
            if source.is_some() {
                menu = menu
                    .separator()
                    .item(PopupItem::new("pivot-source-rows", "Show Source Rows"));
            }
            self.changed();
            return tx.popup_menu(menu, at, move |s: &mut Canvas, id, tx| match id {
                Some("pivot-source-rows") => {
                    if let Some(was) = source {
                        s.show_source(was, tx);
                    }
                }
                Some(id @ ("open-link" | "copy-link")) => s.use_link(link.as_ref(), id, tx),
                Some(id) => s.command(id, tx),
                None => {}
            });
        }
        let sheet = &p.tables[i].sheet;
        let noted = p
            .structure_ranges()
            .iter()
            .any(|r| !sheet.noted(*r).is_empty());
        let here = sheet.note(p.cell()).is_some();
        let write = PopupItem::new("note", if here { "Edit Note…" } else { "Add Note…" });
        let menu = menu.separator().item(write);
        let menu = match noted {
            true => menu.item(PopupItem::new("delete-notes", "Delete Note")),
            false => menu,
        };
        let joining = [
            ("merge-cells", "Merge Cells"),
            ("unmerge-cells", "Unmerge Cells"),
        ];
        let joining = joining.into_iter().skip(target.is_heading().into());
        let joining = joining.filter(|(id, _)| self.available(id));
        let menu = joining.fold(menu.separator(), |menu, (id, title)| {
            menu.item(PopupItem::new(id, title))
        });
        let hiding: &[&str] = match target {
            Target::Row(_) => &["hide-rows", "show-rows", "move-rows-up", "move-rows-down"],
            Target::Column(_) => &[
                "hide-cols",
                "show-cols",
                "move-cols-left",
                "move-cols-right",
            ],
            _ => &[],
        };
        let hiding = hiding.iter().filter(|id| self.available(id));
        let mut menu = hiding.fold(menu, |menu, &id| {
            menu.item(PopupItem::new(id, self.menu_title(id).unwrap_or_default()))
        });
        if matches!(target, Target::Column(_) | Target::Row(_)) {
            menu = menu
                .separator()
                .item(PopupItem::new("fit-rows", "Fit Selected Rows"))
                .item(PopupItem::new("sort-more", "Sort by Several Columns…"))
                .item(PopupItem::new("filter-more", "Filter Rows…"));
            if let Target::Column(_) = target {
                let p = self.project();
                let id = match p.category_of(i, p.active.1.col) {
                    Some(_) => "remove-category",
                    None => "add-category",
                };
                menu = menu.item(PopupItem::new(id, ""));
            }
            let options = [
                ("header", "Header Row"),
                ("header-col", "Header Column"),
                ("footer", "Footer Row"),
                ("banded", "Alternating Rows"),
                ("gridlines", "Gridlines"),
                ("fill-down", "Fill Down"),
                ("fill-right", "Fill Right"),
            ];
            let options = options.into_iter().map(|(id, title)| {
                PopupItem::new(id, title).checked(self.checked(id).unwrap_or(false))
            });
            menu = menu.submenu("Table Options", PopupMenu::new().items(options));
            self.name_menu(&mut menu);
            menu = group_menu(menu, matches!(target, Target::Column(_)));
        }
        self.changed();
        tx.popup_menu(menu, at, move |s: &mut Canvas, id, tx| {
            if let Some(id) = id {
                if matches!(id, "open-link" | "copy-link") {
                    s.use_link(link.as_ref(), id, tx);
                } else {
                    s.command(id, tx);
                }
            }
        });
    }

    fn name_menu(&self, menu: &mut PopupMenu) {
        for entry in &mut menu.entries {
            match entry {
                PopupEntry::Item(item) => {
                    if let Some(title) = self.menu_title(&item.id) {
                        item.title = title;
                    }
                    item.enabled = self.available(&item.id);
                }
                PopupEntry::Submenu { menu, .. } => self.name_menu(menu),
                _ => {}
            }
        }
    }

    pub(super) fn command(&mut self, id: &str, tx: &mut Tx) {
        if self.refuse_locked(self.locked_command(id), tx) {
            return;
        }
        self.notice = None;
        if pivot::changes_cells(id) && self.is_fixed(tx) {
            return;
        }
        if !self.finish_command(tx) {
            return;
        }
        if matches!(
            id,
            "delete-rows" | "delete-cols" | "row-above" | "row-below" | "col-left" | "col-right"
        ) {
            self.history.name = self.menu_title(id);
        }
        match id {
            "open-link" | "copy-link" => return self.link_action(id, tx),
            "sort-more" | "filter-more" | "header" | "header-col" | "footer" | "banded"
            | "gridlines" | "fill-down" | "fill-right" | "merge-cells" | "unmerge-cells" => {
                return self.act(id, tx);
            }
            _ if categories::named(id) || super::fill::Way::of(id).is_some() => {
                return self.act(id, tx);
            }
            "cut" | "copy" => return self.copy(id == "cut", tx),
            "copy-selection-csv" => return self.copy_csv(tx),
            "paste" => {
                if !self.paste_copied_blank(tx) {
                    tx.request_paste();
                }
                return;
            }
            "paste-values" => return self.paste_values(tx),
            "fit-columns" => self.fit_columns(),
            "fit-rows" => self.fit_selected_rows(),
            "move-cols-left" | "move-cols-right" | "move-rows-up" | "move-rows-down" => {
                return self.move_command(id, tx);
            }
            "hide-rows" | "hide-cols" => self.project_mut().hide(id == "hide-cols"),
            "show-rows" | "show-cols" => self.project_mut().unhide(id == "show-cols"),
            _ if id.starts_with("copy-stat-") => {
                if actions::copy_calculation(self.project().summary(), id, tx) {
                    self.clip = None;
                    self.table_clip = None;
                }
                return;
            }
            "note" => return self.begin_note(tx),
            "delete-notes" => return self.delete_notes(tx),
            "clear" => self.write(""),
            "clear-style" => self.format(id, tx),
            "freeze-row" | "freeze-col" | "filter-clear" => self.project_mut().filter_command(id),
            _ if id.starts_with("filter:") => self.project_mut().filter_command(id),
            _ if id.starts_with("filter-more:") => {
                return self.show_filter(id["filter-more:".len()..].parse().ok(), tx);
            }
            _ => {
                self.structure(id);
                if let Some(message) = self.notice {
                    tx.announce(message, rune::LiveRegion::Assertive);
                }
            }
        }
        self.changed();
        tx.instant();
    }

    pub(super) fn format(&mut self, id: &str, tx: &mut Tx) {
        let currency = (id == "currency").then(|| self.settings.values.currency_command());
        let id = currency.as_deref().unwrap_or(id);
        let id = match id {
            "usd" => "currency",
            "fraction" => "pattern:# ?/?",
            id => id,
        };
        if !self.typing_words() && !self.finish_command(tx) {
            return;
        }
        let p = self.project();
        let (i, mut pos) = (p.active.0, p.cell());
        if matches!(id, "more-decimals" | "fewer-decimals") {
            let Some(next) = p.decimal_cell() else {
                return;
            };
            pos = next;
        }
        let current = p.results.format(i, pos);
        let style = p
            .words()
            .map_or_else(|| p.tables[i].sheet.style(pos), |i| p.charts[i].style);
        let shown = || {
            if (current != Format::Auto || style.decimals.is_some())
                && !matches!(p.results.value(i, pos), Value::Num(_))
            {
                value::display(&Value::Num(1.0), current, style.decimals)
            } else {
                p.results.display(i, pos)
            }
        };
        if let Some(change) = actions::style_change(id, style, shown) {
            self.history.name = Some("Formatting".into());
            let decimals = matches!(id, "more-decimals" | "fewer-decimals");
            self.restyle_with(
                |style, format| {
                    if decimals && !formats::decimal(format) {
                        return;
                    }
                    if decimals && formats::scientific(format) && style.format == Format::Auto {
                        style.format = format;
                    }
                    change(style);
                    if matches!(
                        id,
                        "auto" | "number" | "currency" | "percent" | "date" | "text" | "rating"
                    ) || id.starts_with("pattern:")
                    {
                        style.control = None;
                    }
                },
                tx,
            );
        }
    }

    pub(super) fn restyle(&mut self, change: impl Fn(&mut Style), tx: &mut Tx) {
        self.restyle_with(|style, _| change(style), tx);
    }

    pub(super) fn restyle_with(&mut self, change: impl Fn(&mut Style, Format), tx: &mut Tx) {
        if self.project().words().is_some() {
            self.end_rename(true);
            return self.restyle_words(
                |style| {
                    let format = style.format;
                    change(style, format);
                },
                tx,
            );
        }
        if self.finish_command(tx) {
            self.restyle_selection(change, tx);
        }
    }

    /// Styles the selected cells without finishing an edit first.
    pub(super) fn restyle_selection(&mut self, change: impl Fn(&mut Style, Format), tx: &mut Tx) {
        if self.is_fixed(tx) {
            return;
        }
        let p = self.project_mut();
        if !p.cells_selected() {
            return;
        }
        // Unlike the single-sheet grid, the canvas has finite table edges.
        // Apply styles even to the empty part of a whole column or row.
        let ranges = p.ranges();
        let (i, results) = (p.active.0, &p.results);
        for range in ranges {
            p.tables[i].restyle_cells(range, |style, pos| change(style, results.format(i, pos)));
        }
        p.recalculate();
        self.changed();
        tx.instant();
    }
}

impl Table {
    pub(super) fn restyle_cells(&mut self, range: Rect, change: impl Fn(&mut Style, Pos)) {
        for pos in range.iter() {
            if !self.visible(pos) {
                continue;
            }
            for at in self.area(pos).iter() {
                let mut cell = self.sheet.cell(at).cloned().unwrap_or_default();
                let before = cell.style;
                change(&mut cell.style, pos);
                if at != pos {
                    // It shows once the cells come apart. What they accept and the lines between
                    // them are their own.
                    cell.style = Style {
                        format: before.format,
                        decimals: before.decimals,
                        control: before.control,
                        borders: before.borders,
                        ..cell.style
                    };
                }
                self.sheet.put(at, cell);
            }
        }
    }
}
