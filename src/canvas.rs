//! A workspace of named canvases in Rune. Table indices are stable
//! identities, independent of the tables' positions and drawing order.

mod calc;
mod charts;
mod clipboard;
mod columns;
mod commands;
mod filters;
mod formulas;
mod inspector;
mod layout;
mod names;
mod persistence;
mod sidebar;
mod structure;
mod table_controls;
#[cfg(test)]
mod tests;
mod view;

use crate::edit::Place;
use crate::engine::{HAlign, Pos, Rect, Sheet, Style, Tint};
use crate::grid;
use rune::{AppSpec, Key, KeyEvent, Live, TextEdit, Titlebar, Tx};

const INITIAL_COLS: u32 = 4;
const INITIAL_ROWS: u32 = 6;
const WINDOW: (f32, f32) = (1420.0, 800.0);

struct Table {
    name: String,
    sheet: Sheet,
    cols: u32,
    rows: u32,
    position: Live<[f32; 2]>,
    tint: Tint,
    banded: bool,
    gridlines: bool,
    freeze_row: bool,
    freeze_col: bool,
    filter: Option<filters::Filter>,
}

impl Table {
    fn new(name: &str, mut sheet: Sheet) -> Self {
        sheet.header = true;
        Self {
            name: name.to_owned(),
            sheet,
            cols: INITIAL_COLS,
            rows: INITIAL_ROWS,
            position: Live::new([0.0; 2]),
            tint: Tint::Blue,
            banded: false,
            gridlines: true,
            freeze_row: false,
            freeze_col: false,
            filter: None,
        }
    }

    fn clamp(&self, p: Pos) -> Pos {
        Pos::new(p.col.min(self.cols - 1), p.row.min(self.rows - 1))
    }
}

pub(super) fn run() {
    // Rendering a snapshot or playing a script must never edit someone's work.
    if rune::is_headless() {
        build().run();
        return;
    }
    match Canvas::launch() {
        Ok(s) => app(s.window).with_state(s).run(),
        Err(err) => {
            eprintln!("Could not open canvases: {err}");
            rune::MessageDialog::new("Couldn’t open your canvases")
                .detail(err.to_string())
                .button(rune::MessageButton::default_action("OK"))
                .try_show();
        }
    }
}

fn build() -> rune::App<Canvas> {
    app(WINDOW)
}

fn app(size: (f32, f32)) -> rune::App<Canvas> {
    rune::App::new(AppSpec {
        min_size: Some((740.0, 440.0)),
        families: ("system-ui", "ui-monospace"),
        on_key: Some(Canvas::key),
        poll: Some(Canvas::poll),
        ..AppSpec::new("Tables Canvas", size, Canvas::new, view::view)
    })
    .titlebar(Titlebar::new(view::BAR))
    .on_close_request(Canvas::confirm_close)
    .on_quit_request(Canvas::confirm_quit)
    .on_close(Canvas::leave)
    .on_quit(Canvas::leave)
    .on_popup_menu(|s: &mut Canvas, request, _| s.menu = Some(request))
}

fn sample(name: &str, rows: [[&str; INITIAL_COLS as usize]; INITIAL_ROWS as usize]) -> Table {
    let mut sheet = Sheet::default();
    for (r, row) in rows.into_iter().enumerate() {
        for (c, input) in row.into_iter().enumerate() {
            sheet.enter(Pos::new(c as u32, r as u32), input);
        }
    }
    sheet.restyle(
        Rect::new(Pos::new(0, 0), Pos::new(INITIAL_COLS - 1, 0)),
        |style| style.bold = true,
    );
    sheet.restyle(
        Rect::new(Pos::new(1, 0), Pos::new(INITIAL_COLS - 1, 0)),
        |style| style.align = Some(HAlign::Right),
    );
    // Keep the total row styled even when more rows are added below it.
    let last = INITIAL_ROWS - 1;
    sheet.restyle(
        Rect::new(Pos::new(0, last), Pos::new(INITIAL_COLS - 1, last)),
        |style| style.bold = true,
    );
    Table::new(name, sheet)
}

// Tables, their calculation space, and the current view belong to one canvas.
struct Project {
    name: String,
    tables: Vec<Table>,
    order: Vec<usize>,
    results: calc::Results,
    pan: Live<[f32; 2]>,
    dot_offset: Live<[f32; 2]>,
    active: (usize, Pos),
    far: Option<Pos>,
    // Empty when working with cells. Otherwise these are whole tables.
    selected: Vec<usize>,
    charts: Vec<charts::Chart>,
    chart: Option<usize>,
}

impl Project {
    fn new(name: String, tables: Vec<Table>) -> Self {
        let mut project = Self {
            name,
            order: (0..tables.len()).collect(),
            tables,
            results: calc::Results::default(),
            pan: Live::new([0.0; 2]),
            dot_offset: Live::new([0.0; 2]),
            active: (0, Pos::new(0, 0)),
            far: None,
            selected: vec![],
            charts: vec![],
            chart: None,
        };
        project.recalculate();
        project
    }

    fn range(&self) -> Rect {
        Rect::new(self.active.1, self.far.unwrap_or(self.active.1))
    }

    fn style(&self) -> Style {
        let (i, pos) = self.active;
        self.tables[i].sheet.style(pos)
    }

    fn recalculate(&mut self) {
        self.results.run(&self.tables);
        self.refresh_filters();
    }

    fn cells_selected(&self) -> bool {
        self.selected.is_empty() && self.chart.is_none()
    }

    fn active_visible(&self) -> bool {
        self.tables[self.active.0].row_visible(self.active.1.row)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rename {
    Project,
    Table(usize),
}

impl Rename {
    fn key(self) -> &'static str {
        match self {
            Self::Project => "canvas-name",
            Self::Table(_) => "table-name",
        }
    }
}

struct Canvas {
    storage: Option<persistence::Autosave>,
    window: (f32, f32),
    initial_layout: bool,
    projects: Vec<Project>,
    current: usize,
    deleted: Vec<Project>,
    clip: Option<clipboard::Clipboard>,
    notice: Option<&'static str>,
    sidebar: bool,
    search: TextEdit,
    inspector: bool,
    menu: Option<rune::PopupMenuRequest>,
    drag_origins: Vec<(usize, [f32; 2])>,
    viewport: [f32; 2],
    resizing: Option<usize>,
    renaming: Option<Rename>,
    title: TextEdit,
    dots: rune::Pixels,
    editing: Option<Place>,
    input: TextEdit,
    functions: Option<formulas::Browser>,
    chart_data: Option<(usize, Rect)>,
    // A reference being picked with the pointer, and where it starts in the editor.
    picking: Option<(usize, Rect, usize)>,
}

impl Canvas {
    fn new() -> Self {
        let tables = vec![
            sample(
                "Revenue",
                [
                    ["Channel", "Sales", "Costs", "Profit"],
                    ["Online", "$4800", "$1900", "=B2-C2"],
                    ["Retail", "$3200", "$1650", "=B3-C3"],
                    ["Wholesale", "$2400", "$1100", "=B4-C4"],
                    ["Events", "$1600", "$550", "=B5-C5"],
                    ["Total", "=SUM(B2:B5)", "=SUM(C2:C5)", "=B6-C6"],
                ],
            ),
            sample(
                "Summary",
                [
                    ["Metric", "Actual", "Target", "Difference"],
                    ["Revenue", "=SUM(Revenue::B2:B5)", "$11000", "=B2-C2"],
                    ["Costs", "=Revenue::C6", "$5500", "=B3-C3"],
                    ["Avg. sales", "=AVERAGE(Revenue::B2:B5)", "=C2/4", "=B4-C4"],
                    ["Peak sales", "=MAX(Revenue::B2:B5)", "$4500", "=B5-C5"],
                    ["Profit", "=B2-B3", "=C2-C3", "=B6-C6"],
                ],
            ),
        ];
        let mut demo = Project::new("Sales overview".into(), tables);
        demo.tables[1].tint = Tint::Green;
        demo.active = (1, Pos::new(1, 1));
        Self::with_projects(vec![demo])
    }

    fn with_projects(projects: Vec<Project>) -> Self {
        Self {
            storage: None,
            window: WINDOW,
            initial_layout: true,
            projects,
            current: 0,
            deleted: vec![],
            clip: None,
            notice: None,
            sidebar: true,
            search: TextEdit::new(""),
            inspector: false,
            menu: None,
            drag_origins: vec![],
            viewport: [0.0; 2],
            resizing: None,
            renaming: None,
            title: TextEdit::new(""),
            dots: view::dot_tile(),
            editing: None,
            input: TextEdit::new(""),
            functions: None,
            chart_data: None,
            picking: None,
        }
    }

    fn project(&self) -> &Project {
        &self.projects[self.current]
    }

    fn project_mut(&mut self) -> &mut Project {
        self.changed();
        &mut self.projects[self.current]
    }

    fn toggle_sidebar(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        if tx.text_focused() && self.editing.is_none() {
            tx.blur();
        }
        self.sidebar = !self.sidebar;
        self.changed();
        tx.instant();
    }

    fn focus_search(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        if self.editing.is_some() {
            self.finish(true, tx);
            tx.focus("canvas-search", false);
        }
    }

    fn switch_project(&mut self, index: usize, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        self.chart_data = None;
        self.current = index;
        self.changed();
        self.notice = None;
        tx.blur();
        tx.instant();
    }

    fn new_project(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        let name = (1..)
            .map(|n| format!("Canvas {n}"))
            .find(|name| !self.projects.iter().any(|p| names::same(&p.name, name)))
            .unwrap();
        self.search.clear();
        self.projects.push(Project::new(
            name,
            vec![Table::new("Table1", Sheet::default())],
        ));
        self.switch_project(self.projects.len() - 1, tx);
        self.reset_layout();
        self.sidebar = true;
        tx.scroll_to_bottom_instant("canvas-list");
        self.rename_project(tx);
    }

    fn raise(&mut self, i: usize) {
        let p = self.project_mut();
        p.order.retain(|id| *id != i);
        p.order.push(i);
    }

    fn add_table(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        if self.project().free_columns() < INITIAL_COLS {
            return;
        }
        let name = (1..)
            .map(|n| format!("Table{n}"))
            .find(|name| {
                !self
                    .project()
                    .tables
                    .iter()
                    .any(|t| names::same(&t.name, name))
            })
            .unwrap();
        let mut table = Table::new(&name, Sheet::default());
        let i = self.project().tables.len();
        let palette = [
            Tint::Blue,
            Tint::Green,
            Tint::Purple,
            Tint::Orange,
            Tint::Teal,
        ];
        table.tint = palette[i % palette.len()];
        self.deselect_chart();
        table
            .position
            .set(self.project().place_object(table.size(), self.viewport));
        let p = self.project_mut();
        p.tables.push(table);
        p.order.push(i);
        p.selected.clear();
        p.far = None;
        p.active = (i, Pos::new(0, 0));
        p.recalculate();
        tx.blur();
        tx.instant();
    }

    fn begin_rename(&mut self, i: usize, tx: &mut Tx) {
        self.deselect_chart();
        self.raise(i);
        self.rename(Rename::Table(i), tx);
    }

    fn rename_project(&mut self, tx: &mut Tx) {
        self.search.clear();
        self.rename(Rename::Project, tx);
    }

    fn rename(&mut self, target: Rename, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        self.renaming = Some(target);
        let name = match target {
            Rename::Project => &self.project().name,
            Rename::Table(i) => &self.project().tables[i].name,
        };
        self.title = TextEdit::new(name.clone());
        self.title.set_selection(0, self.title.text.len());
        tx.focus(target.key(), false);
        tx.instant();
    }

    fn name_error(&self) -> Option<&'static str> {
        let target = self.renaming?;
        let name = self.title.text.trim();
        if name.is_empty() {
            return Some("Enter a name.");
        }
        let duplicate = match target {
            Rename::Project => self
                .projects
                .iter()
                .enumerate()
                .any(|(j, p)| j != self.current && names::same(&p.name, name)),
            Rename::Table(i) => self
                .project()
                .tables
                .iter()
                .enumerate()
                .any(|(j, t)| j != i && names::same(&t.name, name)),
        };
        duplicate.then_some("That name is already in use. Choose another name.")
    }

    fn end_rename(&mut self, commit: bool) {
        let Some(target) = self.renaming else { return };
        let valid = self.name_error().is_none();
        self.renaming = None;
        if !commit || !valid {
            return;
        }
        self.changed();
        let new = self.title.text.trim();
        let project = &mut self.projects[self.current];
        let Rename::Table(i) = target else {
            project.name = new.to_owned();
            return;
        };
        if project.tables[i].name == new {
            return;
        }
        // Only this canvas owns references to this name.
        let old = std::mem::replace(&mut project.tables[i].name, new.to_owned());
        for table in &mut project.tables {
            let edits: Vec<_> = table
                .sheet
                .cells()
                .iter()
                .filter(|(_, cell)| cell.is_formula())
                .filter_map(|(&p, cell)| {
                    let input = names::renamed(&cell.input, &old, new);
                    (input != *cell.input).then_some((p, input))
                })
                .collect();
            for (p, input) in edits {
                table.sheet.enter(p, &input);
            }
        }
        project.recalculate();
    }

    fn rename_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        match ev.key {
            Key::Escape => self.end_rename(false),
            Key::Enter | Key::Tab => {
                if self.name_error().is_some() {
                    self.title.set_selection(0, self.title.text.len());
                    return true;
                }
                self.end_rename(true);
            }
            _ => return false,
        }
        tx.blur();
        tx.instant();
        true
    }

    fn raw(&self) -> &str {
        let p = self.project();
        p.tables[p.active.0].sheet.input(p.active.1)
    }

    fn begin(&mut self, place: Place, typed: Option<&str>, tx: &mut Tx) {
        if !self.project().active_visible() {
            return;
        }
        self.end_rename(true);
        if self.editing.is_none() {
            self.project_mut().far = None;
            self.input = TextEdit::new(typed.unwrap_or_else(|| self.raw()).to_owned());
            self.input.set_caret(self.input.text.len());
        }
        self.editing = Some(place);
        tx.focus(place.key(), false);
        tx.instant();
    }

    fn write(&mut self, text: &str) {
        let project = self.project_mut();
        let (i, p) = project.active;
        let range = project.range();
        let table = &mut project.tables[i];
        if text.is_empty() {
            for row in range.min.row..=range.max.row {
                if table.row_visible(row) {
                    table.sheet.clear(Rect::new(
                        Pos::new(range.min.col, row),
                        Pos::new(range.max.col, row),
                    ));
                }
            }
        } else if table.row_visible(p.row) {
            table.sheet.enter(p, text);
        } else {
            return;
        }
        project.recalculate();
    }

    fn finish(&mut self, commit: bool, tx: &mut Tx) {
        if self.editing.take().is_none() {
            return;
        }
        if commit && self.raw() != self.input.text {
            self.write(&crate::edit::tidy(&self.input.text));
        }
        self.picking = None;
        tx.blur();
        tx.instant();
    }

    fn step(&mut self, (dx, dy): (i32, i32), extend: bool) {
        let project = self.project_mut();
        let (i, anchor) = project.active;
        let p = if extend {
            project.far.unwrap_or(anchor)
        } else {
            anchor
        };
        let end = project.tables[i].clamp(Pos::new(
            p.col.saturating_add_signed(dx),
            project.tables[i].next_row(p.row, dy),
        ));
        project.far = extend.then_some(end);
        if !extend {
            project.active.1 = end;
        }
    }

    fn select_all_tables(&mut self, tx: &mut Tx) {
        self.deselect_chart();
        self.end_rename(true);
        self.finish(true, tx);
        let p = self.project_mut();
        p.far = None;
        p.selected = (0..p.tables.len()).collect();
        tx.instant();
    }

    fn key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.renaming.is_some()
            || self.editing.is_some()
            || self.resizing.is_some()
            || self.menu.is_some()
            || self.functions.is_some()
            || tx.text_focused()
            || !self.drag_origins.is_empty()
        {
            return false;
        }
        if self.chart_key(ev, tx) {
            return true;
        }
        if let Key::Command(c) = ev.key {
            match c {
                'a' => self.select_all_tables(tx),
                'c' | 'x' if self.project().cells_selected() => self.copy(c == 'x', tx),
                'v' if self.project().cells_selected() => tx.request_paste(),
                'b' if self.project().cells_selected() => self.format("bold", tx),
                'i' if self.project().cells_selected() => self.format("italic", tx),
                'n' => self.new_project(tx),
                '\\' => self.toggle_sidebar(tx),
                _ => return false,
            }
            return true;
        }
        if ev.mods.cmd || ev.mods.ctrl {
            return false;
        }
        if ev.key == Key::Escape {
            self.clip = None;
            self.notice = None;
            let p = self.project_mut();
            p.selected.clear();
            p.far = None;
            return true;
        }
        if !self.project().cells_selected() || !self.project().active_visible() {
            return false;
        }
        match &ev.key {
            Key::Text(t) if !t.chars().any(char::is_control) => {
                self.begin(Place::Cell, Some(t), tx)
            }
            Key::Enter | Key::Function(2) => self.begin(Place::Cell, None, tx),
            Key::Backspace | Key::Delete => self.write(""),
            Key::Tab => self.step((if ev.mods.shift { -1 } else { 1 }, 0), false),
            _ => match grid::arrow(&ev.key) {
                Some(delta) => self.step(delta, ev.mods.shift),
                None => return false,
            },
        }
        true
    }

    fn edit_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let step = if ev.mods.shift { -1 } else { 1 };
        match ev.key {
            Key::Escape => self.finish(false, tx),
            Key::Enter | Key::Tab => {
                self.finish(true, tx);
                self.step(
                    if ev.key == Key::Tab {
                        (step, 0)
                    } else {
                        (0, step)
                    },
                    false,
                );
            }
            _ => return false,
        }
        true
    }
}
