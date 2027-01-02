//! A workspace of named canvases in Rune. Local references use table indices.
//! Persistent identities are independent of names, indices and drawing order.

#[cfg(unix)]
mod agent;
mod agent_changes;
mod agent_connections;
#[cfg(target_os = "macos")]
mod agent_picture;
mod agent_settings;
#[cfg(target_os = "macos")]
mod applescript;
#[cfg(target_os = "macos")]
mod assistant;
mod borders;
mod calc;
mod canvas_order;
mod captions;
mod carrying;
mod categories;
mod charts;
mod clean;
#[cfg(unix)]
pub(super) mod cli;
mod clipboard;
mod columns;
mod commands;
mod completion;
mod completion_match;
mod continued;
mod controls;
mod custom_formats;
mod data_formats;
mod dimensions;
mod duplicates;
mod durations;
mod errors;
mod files;
mod fill;
mod filters;
mod find;

mod footer_preview;
mod formats;
mod formula_view;
mod formulas;
mod google;
mod guides;
mod heatmap;
mod hidden;
mod history;
mod html_copy;
mod images;
mod inspector;
mod inspector_pages;
mod join;
mod keys;
mod layers;
mod layout;
mod links;
mod locks;
mod menus;
mod merged_blocks;
mod merges;
mod mixed;
mod moving;
mod names;
mod notes;
mod notices;
mod number_options;
mod numbers;
mod numerals;
mod object_keys;
mod objects;
mod opening;
mod organize;
mod overflow;
mod painter;
mod panel_controls;
mod persistence;
mod pivot;
mod places;
#[cfg(target_os = "macos")]
mod printing;
mod references;
mod rows;
mod rules;
mod script_guide;
mod script_menu;
#[cfg(target_os = "macos")]
mod script_run;
mod scripts;
mod selection_table;
mod settings;
mod several;
mod shapes;
mod sharing;
mod shortcuts;
mod sidebar;
mod sliders;
mod spelling;
mod split;
mod spoken;
mod structure;
mod suggest;
mod table_controls;
mod table_styles;
mod templates;
#[cfg(test)]
mod tests;
mod totals;
mod transpose;
mod view;
mod xlsx;
mod xlsx_formulas;
mod xlsx_looks;
mod xlsx_parts;
mod xlsx_read;
mod xlsx_regions;
mod xml;
mod zipped;

#[cfg(unix)]
pub(super) use agent::SERVICE;

use crate::edit::Place;
use crate::engine::{Format, HAlign, Pos, Rect, Sheet, Style, Tint, value::editable};
use crate::grid;
use layout::Zoom;
use rune::{AppSpec, Key, KeyEvent, Live, Mods, TextEdit, Titlebar, Tx};
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const INITIAL_COLS: u32 = 4;
const INITIAL_ROWS: u32 = 6;
const WINDOW: (f32, f32) = (1420.0, 800.0);
const MIN_ZOOM: f32 = 0.001;
const MAX_ZOOM: f32 = 4.0;

struct Table {
    id: Uuid,
    sheet_id: Option<i32>,
    name: String,
    locked: bool,
    show_title: bool,
    show_caption: bool,
    caption: String,
    sheet: Sheet,
    cols: u32,
    rows: u32,
    position: Live<[f32; 2]>,
    tint: Tint,
    design: table_styles::Design,
    /// The first column names its rows. Whether the first row names its columns is in the sheet.
    header_col: bool,
    /// The last row closes the table, as totals do: it stays last and is never sorted or hidden.
    footer: bool,
    banded: bool,
    gridlines: bool,
    freeze_row: bool,
    freeze_col: bool,
    filter: Option<filters::Filter>,
    /// Cells that pass one of these get its colors, and the first one wins.
    rules: Vec<rules::Rule>,
    /// The columns its rows are sorted by, the first one first, and whether from Z to A.
    sort: Vec<(u32, bool)>,
    categories: categories::Categories,
    /// The groups its rows are in, found again with every change.
    sections: std::sync::Arc<categories::Sections>,
    /// Rows that someone gave a height.
    heights: BTreeMap<u32, f32>,
    /// Rows and columns that someone hid.
    hidden_rows: BTreeSet<u32>,
    hidden_cols: BTreeSet<u32>,
    /// Cells that are one.
    merges: merges::Merges,
    /// Where Google has its rows and columns.
    places: places::Places,
    /// Those that just came apart and why, until someone hears about it.
    apart: Vec<(Rect, &'static str)>,
    /// Rows that wrapped text makes higher, worked out again with every change.
    fitted: BTreeMap<u32, f32>,
    /// What it summarizes, if it is a pivot table, and whether that can't be shown right now.
    pivot: Option<pivot::Pivot>,
    failed: bool,
    /// Where the groups are in its cells.
    grouped: Option<[[u32; 3]; 2]>,
    basis: Option<pivot::drill::Basis>,
    data: Option<std::sync::Arc<pivot::data::Data>>,
    ideas: Vec<pivot::ideas::Idea>,
}

impl Table {
    fn tint_for(index: usize) -> Tint {
        let palette = [
            Tint::Blue,
            Tint::Green,
            Tint::Purple,
            Tint::Orange,
            Tint::Teal,
        ];
        palette[index % palette.len()]
    }

    fn new(name: &str, mut sheet: Sheet) -> Self {
        sheet.header = true;
        Self {
            id: Uuid::new_v4(),
            sheet_id: None,
            name: name.to_owned(),
            locked: false,
            show_title: true,
            show_caption: false,
            caption: String::new(),
            sheet,
            cols: INITIAL_COLS,
            rows: INITIAL_ROWS,
            position: Live::new([0.0; 2]),
            tint: Tint::Blue,
            design: table_styles::Design::default(),
            header_col: false,
            footer: false,
            banded: false,
            gridlines: true,
            freeze_row: false,
            freeze_col: false,
            filter: None,
            rules: vec![],
            sort: vec![],
            categories: categories::Categories::default(),
            sections: Default::default(),
            heights: BTreeMap::new(),
            hidden_rows: BTreeSet::new(),
            hidden_cols: BTreeSet::new(),
            merges: Default::default(),
            places: Default::default(),
            apart: vec![],
            fitted: BTreeMap::new(),
            pivot: None,
            failed: false,
            grouped: None,
            basis: None,
            data: None,
            ideas: vec![],
        }
    }

    fn is_footer(&self, row: u32) -> bool {
        self.footer && row > 0 && row + 1 == self.rows
    }

    fn clamp(&self, p: Pos) -> Pos {
        Pos::new(p.col.min(self.cols - 1), p.row.min(self.rows - 1))
    }

    fn same(&self, other: &Self) -> bool {
        self.alike(other) && self.position.get() == other.position.get()
    }

    /// The same but for its place.
    // Name every field, so that adding one means deciding whether undo restores it.
    fn alike(&self, other: &Self) -> bool {
        let Self {
            id,
            sheet_id: _,
            name,
            locked,
            show_title,
            show_caption,
            caption,
            sheet,
            cols,
            rows,
            position: _,
            tint,
            design,
            header_col,
            footer,
            banded,
            gridlines,
            freeze_row,
            freeze_col,
            filter,
            rules,
            sort,
            categories,
            sections: _,
            heights,
            hidden_rows,
            hidden_cols,
            merges,
            places,
            apart: _,
            fitted: _,
            pivot,
            failed: _,
            grouped: _,
            basis: _,
            data: _,
            ideas: _,
        } = self;
        *id == other.id
            && *name == other.name
            && *locked == other.locked
            && (*show_title, *show_caption) == (other.show_title, other.show_caption)
            && *caption == other.caption
            && sheet.same(&other.sheet)
            && (*cols, *rows) == (other.cols, other.rows)
            && *tint == other.tint
            && *design == other.design
            && (*header_col, *footer) == (other.header_col, other.footer)
            && (*banded, *gridlines) == (other.banded, other.gridlines)
            && (*freeze_row, *freeze_col) == (other.freeze_row, other.freeze_col)
            && *filter == other.filter
            && *rules == other.rules
            && *sort == other.sort
            && *categories == other.categories
            && *heights == other.heights
            && (hidden_rows, hidden_cols) == (&other.hidden_rows, &other.hidden_cols)
            && *merges == other.merges
            && *places == other.places
            && *pivot == other.pivot
    }
}

// Copies are independent. A cloned live position would keep following the original.
impl Clone for Table {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            sheet_id: self.sheet_id,
            name: self.name.clone(),
            locked: self.locked,
            show_title: self.show_title,
            show_caption: self.show_caption,
            caption: self.caption.clone(),
            sheet: self.sheet.clone(),
            cols: self.cols,
            rows: self.rows,
            position: Live::new(self.position.get()),
            tint: self.tint,
            design: self.design,
            header_col: self.header_col,
            footer: self.footer,
            banded: self.banded,
            gridlines: self.gridlines,
            freeze_row: self.freeze_row,
            freeze_col: self.freeze_col,
            filter: self.filter.clone(),
            rules: self.rules.clone(),
            sort: self.sort.clone(),
            categories: self.categories.clone(),
            sections: self.sections.clone(),
            heights: self.heights.clone(),
            hidden_rows: self.hidden_rows.clone(),
            hidden_cols: self.hidden_cols.clone(),
            merges: self.merges.clone(),
            places: self.places.clone(),
            apart: vec![],
            fitted: self.fitted.clone(),
            pivot: self.pivot.clone(),
            failed: self.failed,
            grouped: self.grouped,
            basis: self.basis.clone(),
            data: self.data.clone(),
            ideas: self.ideas.clone(),
        }
    }
}

pub(super) fn run() {
    // Rendering a snapshot or playing a script must never edit someone's work.
    if rune::is_headless() {
        let app = build();
        let s = Canvas::new().with_menus(app.handle());
        app.with_state(s).run();
        return;
    }
    match Canvas::launch() {
        Ok(s) => {
            let app = app(s.window);
            let s = s.with_menus(app.handle());
            #[cfg(target_os = "macos")]
            let s = s.with_google(app.handle()).with_assistant(app.handle());
            #[cfg(target_os = "macos")]
            {
                tables_macos_auth::scrolling::watch();
                applescript::listen(app.handle());
            }
            #[cfg(unix)]
            let app = {
                let handle = app.handle();
                let app = app.on_ready(move |_| {
                    crate::mcp::listen(&SERVICE, agent::call, handle.clone());
                });
                if behind() { app.open_inactive() } else { app }
            };
            app.with_state(s).run();
        }
        // An agent asked, perhaps while the app was starting. Nobody is there to read a dialog.
        Err(err) if behind() => eprintln!("Could not open canvases: {err}"),
        Err(err) => {
            eprintln!("Could not open canvases: {err}");
            rune::MessageDialog::new("Couldn’t open your canvases")
                .detail(err.to_string())
                .button(rune::MessageButton::default_action("OK"))
                .try_show();
        }
    }
}

/// Whether an agent opened the app, behind the window in use.
fn behind() -> bool {
    #[cfg(unix)]
    return std::env::args().any(|arg| arg == crate::mcp::BEHIND);
    #[cfg(not(unix))]
    false
}

fn build() -> rune::App<Canvas> {
    app(WINDOW)
}

fn app(size: (f32, f32)) -> rune::App<Canvas> {
    let app = rune::App::new(AppSpec {
        min_size: Some((740.0, 440.0)),
        families: ("system-ui", "ui-monospace"),
        on_key: Some(Canvas::key),
        poll: Some(Canvas::poll),
        setup: Some(|s: &mut Canvas, waker| s.images.wake(waker)),
        ..AppSpec::new("Tables Canvas", size, Canvas::new, view::view)
    })
    .on_key_capture(Canvas::opening_key)
    .tab_visits_controls(true)
    .on_open_files(Canvas::open_documents)
    .in_window_popup_menus(rune::is_headless())
    .transparent(cfg!(target_os = "macos"))
    .titlebar(Titlebar::new(view::BAR))
    .on_close_request(Canvas::confirm_close)
    .on_quit_request(Canvas::confirm_quit)
    .on_close(Canvas::leave)
    .on_quit(Canvas::leave)
    .on_popup_menu(|s: &mut Canvas, request, _| s.menu = Some(request))
    .on_modifiers(Canvas::modifiers);
    menus::initial().into_iter().fold(app, rune::App::menu_item)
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
    id: Uuid,
    google: Option<google::Link>,
    name: String,
    tables: Vec<Table>,
    tables_expanded: bool,
    order: Vec<usize>,
    stacking: Vec<layers::Layer>,
    mixed: Vec<layers::Layer>,
    results: calc::Results,
    decimal_cache: Cell<Option<formats::DecimalCache>>,
    number_cache: std::cell::RefCell<Option<number_options::Cache>>,
    /// Rows and columns that changed places lately, for cells that someone has cut.
    moves: Vec<(Uuid, clipboard::CellMove)>,
    /// Rows that went to their groups since the last event was over.
    shifts: Vec<categories::Shift>,
    /// How often columns may have moved, to tell that a number of one is out of date.
    reshaped: u64,
    zoom: f32,
    pan: Live<[f32; 2]>,
    dot_offset: Live<[f32; 2]>,
    /// Whether zooming took the camera to where it is, and nothing else has set it since.
    zoomed_here: Cell<bool>,
    active: (usize, Pos),
    far: Option<Pos>,
    /// What of these came from the headings.
    headed: Option<several::Headed>,
    grown: std::cell::RefCell<Option<merges::Grown>>,
    stand: std::cell::RefCell<Option<merges::Stand>>,
    // Empty when working with cells. Otherwise these are whole tables.
    selected: Vec<usize>,
    charts: Vec<charts::Chart>,
    chart: Option<usize>,
}

impl Project {
    fn new(name: String, tables: Vec<Table>) -> Self {
        Self::with_id(Uuid::new_v4(), name, tables)
    }

    fn with_id(id: Uuid, name: String, tables: Vec<Table>) -> Self {
        let mut project = Self::bare(id, name, tables);
        project.recalculate();
        project
    }

    /// One that is still being put together. It has to be recalculated once all of it is there.
    fn bare(id: Uuid, name: String, tables: Vec<Table>) -> Self {
        let project = Self {
            id,
            google: None,
            name,
            order: (0..tables.len()).collect(),
            stacking: tables.iter().map(|t| layers::Layer::Table(t.id)).collect(),
            mixed: vec![],
            tables,
            tables_expanded: true,
            results: calc::Results::default(),
            decimal_cache: Cell::new(None),
            number_cache: Default::default(),
            moves: vec![],
            shifts: vec![],
            reshaped: 0,
            zoom: 1.0,
            pan: Live::new([0.0; 2]),
            dot_offset: Live::new([0.0; 2]),
            zoomed_here: Cell::new(false),
            active: (0, Pos::new(0, 0)),
            far: None,
            headed: None,
            grown: Default::default(),
            stand: Default::default(),
            selected: vec![],
            charts: vec![],
            chart: None,
        };
        project.pan_to([layout::EDGE; 2]);
        project
    }

    fn new_table_name(&self) -> String {
        (1..)
            .map(|n| format!("Table{n}"))
            .find(|name| !self.tables.iter().any(|t| names::same(&t.name, name)))
            .unwrap()
    }

    fn summary(&self) -> crate::engine::sheet::Summary {
        let i = self.active.0;
        let parts = self.ranges();
        self.results.summaries(i, &self.tables[i], &parts)
    }

    fn style(&self) -> Style {
        self.tables[self.active.0].sheet.style(self.cell())
    }

    fn recalculate(&mut self) {
        self.settle_merges();
        self.results.run(&self.tables);
        self.refresh();
    }

    fn ensure_calculated(&mut self) {
        if !self.results.ready() {
            self.recalculate();
        }
    }

    /// After a change that no formula sees, such as which rows are headings.
    fn refresh(&mut self) {
        self.results.populations.get_mut().clear();
        self.refresh_pivots();
        self.refresh_filters();
        self.fit_rows();
        self.anchor();
    }

    fn cells_selected(&self) -> bool {
        self.selected.is_empty() && self.chart.is_none()
    }

    fn active_visible(&self) -> bool {
        self.tables[self.active.0].visible(self.cell())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rename {
    Project,
    Table(usize),
    Chart(usize),
    Axis(uuid::Uuid, charts::bounds::Side),
    AxisTitle(uuid::Uuid, bool),
}

impl Rename {
    fn key(self) -> &'static str {
        match self {
            Self::Project => "canvas-name",
            Self::Table(_) => "table-name",
            Self::Chart(_) => "chart-name",
            Self::Axis(..) => "chart-axis-value",
            Self::AxisTitle(..) => "chart-axis-title",
        }
    }
}

// What a command just did. It has been read once someone moves on, or after a while.
struct Said {
    message: String,
    until: f64,
    place: history::Place,
    /// It came while the footer had something else to say, and is seen after that.
    waits: bool,
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

struct Canvas {
    mixed_gesture: Option<mixed::Gesture>,
    #[cfg(target_os = "macos")]
    picture: Option<agent_picture::Target>,
    agent_staging: bool,
    agents: agent_settings::Settings,
    connections: Option<agent_connections::Connections>,
    storage: Option<persistence::Autosave>,
    #[cfg(target_os = "macos")]
    google: google::State,
    #[cfg(target_os = "macos")]
    assistant: assistant::State,
    window: (f32, f32),
    initial_layout: bool,
    projects: Vec<Project>,
    current: usize,
    deleted: Vec<Project>,
    history: history::History,
    scripts: scripts::State,
    settings: settings::State,
    /// Tells whether this is the app in use.
    in_front: fn() -> bool,
    clip: Option<clipboard::Clipboard>,
    link_press: Option<links::Link>,
    link_draft: bool,
    table_clip: Option<objects::Tables>,
    notice: Option<&'static str>,
    said: Option<Said>,
    notices: notices::Notices,
    /// Whether files that can become tables are held over the canvas.
    dropping: bool,
    sidebar: bool,
    search: TextEdit,
    search_collapsed: std::collections::HashSet<Uuid>,
    sidebar_hold: Option<sidebar::Hold>,
    find: find::Find,
    references: references::State,
    show_formulas: bool,
    heatmap: heatmap::Scheme,
    quick: Option<crate::quick::Quick>,
    quick_focus: Option<(String, bool)>,
    shortcuts: Option<shortcuts::Panel>,
    script_guide: Option<script_guide::Panel>,
    templates: Option<templates::Panel>,
    personal: templates::Shelf,
    #[cfg(target_os = "macos")]
    printing: Option<printing::Panel>,
    /// The next choice for a cell with a menu.
    choice: TextEdit,
    custom_format: Option<custom_formats::Draft>,
    border: borders::Options,
    noting: Option<notes::Draft>,
    duplicates: Option<duplicates::Draft>,
    splitting: Option<split::Draft>,
    captioning: Option<captions::Draft>,
    sizing: Option<dimensions::Draft>,
    size_inputs: [TextEdit; 2],
    number_open: Option<(Uuid, Uuid, Pos)>,
    slider_drag: Option<sliders::Held>,
    number_draft: Option<number_options::Draft>,
    number_inputs: [TextEdit; 3],
    wording: Option<charts::words::Draft>,
    ranging: Option<pivot::options::Draft>,
    field_drag: Option<pivot::options::drag::Carry>,
    field_geometry: pivot::options::drag::Geometry,
    /// What Copy Style took.
    look: Option<painter::Look>,
    /// What VoiceOver was told is selected.
    heard: Option<String>,
    /// Whether something else than a cell has the keyboard, like a search field or a button.
    elsewhere: bool,
    /// The inspector shows its second page.
    organizing: bool,
    draft: rules::Draft,
    calendar_day: i64,
    rule_tint: Tint,
    sift: rules::Draft,
    inspector: bool,
    inspector_arrange: [bool; inspector_pages::Kind::COUNT],
    /// The files of the images on all canvases, shared with copies of this one.
    images: std::rc::Rc<images::Store>,
    /// Images that were added and are still being read.
    arriving: Vec<images::Arrival>,
    excel: opening::Reader,
    /// The image whose opacity is being dragged.
    fading: Option<Uuid>,
    menu: Option<rune::PopupMenuRequest>,
    menus: menus::Bar,
    drag_origins: Vec<(usize, [f32; 2])>,
    /// Whether the canvas itself is being dragged.
    panning: bool,
    /// Whether the pointer is down on a cell or a heading, and whether that went elsewhere because
    /// rows moved to their groups. Then the rest of the gesture is about nothing there.
    pressing: bool,
    displaced: bool,
    drilling: Option<pivot::drill::Target>,
    /// Where zooming began, for as long as nothing else happens.
    anchor: Option<layout::Anchor>,
    /// Where the canvas was when fingers began to scroll, whether zooming had taken it there, and
    /// when that was.
    touched: Option<([f32; 2], bool, f64)>,
    guides: Vec<guides::Guide>,
    /// How far what is dragged was moved to meet them.
    snapped: [f32; 2],
    viewport: [f32; 2],
    resizing: Option<usize>,
    /// Hidden rows and columns, the active cell, and the table before a resize.
    put_away: (Vec<[BTreeSet<u32>; 2]>, (usize, Pos), Option<Table>),
    /// The dot at the selection's corner while it is being pulled.
    pull: Option<fill::Pull>,
    moving: Option<moving::Heading>,
    stuck: Option<moving::Stuck>,
    choosing: Option<several::Choosing>,
    carrying: Option<carrying::Cells>,
    renaming: Option<Rename>,
    title: TextEdit,
    dots: rune::Pixels,
    editing: Option<Place>,
    input: TextEdit,
    autocompleting: bool,
    spelling: spelling::State,
    completion: completion::Completion,
    /// Started by typing over the cell, so the arrow keys finish it instead of moving the caret.
    /// A click into the text ends that.
    fresh: bool,
    /// Typing replaced the cell, even if a later click changes how the arrow keys work.
    replacing: bool,
    assist: suggest::Assist,
    functions: Option<formulas::Browser>,
    chart_data: Option<(usize, Rect)>,
    // A reference being picked with the pointer, and where it starts in the editor.
    picking: Option<(usize, Rect, usize)>,
    tab_run: Option<keys::TabRun>,
    entry: Option<keys::Entry>,
    /// Until when rows stay where they are for a script in another app.
    rows_held: Option<f64>,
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
            #[cfg(target_os = "macos")]
            picture: None,
            agent_staging: false,
            mixed_gesture: None,
            agents: Default::default(),
            connections: None,
            storage: None,
            #[cfg(target_os = "macos")]
            google: google::State::default(),
            #[cfg(target_os = "macos")]
            assistant: Default::default(),
            window: WINDOW,
            initial_layout: true,
            projects,
            current: 0,
            deleted: vec![],
            history: Default::default(),
            scripts: Default::default(),
            settings: Default::default(),
            #[cfg(target_os = "macos")]
            in_front: tables_macos_auth::in_front,
            #[cfg(not(target_os = "macos"))]
            in_front: || false,
            clip: None,
            link_press: None,
            link_draft: false,
            table_clip: None,
            notice: None,
            said: None,
            notices: Default::default(),
            dropping: false,
            sidebar: true,
            search: TextEdit::new(""),
            search_collapsed: Default::default(),
            sidebar_hold: None,
            find: Default::default(),
            references: Default::default(),
            show_formulas: false,
            heatmap: Default::default(),
            quick: None,
            quick_focus: None,
            shortcuts: None,
            script_guide: None,
            templates: None,
            personal: Default::default(),
            #[cfg(target_os = "macos")]
            printing: None,
            choice: TextEdit::new(""),
            custom_format: None,
            border: Default::default(),
            noting: None,
            duplicates: None,
            splitting: None,
            captioning: None,
            sizing: None,
            size_inputs: [0, 1].map(|_| TextEdit::new("")),
            number_open: None,
            slider_drag: None,
            number_draft: None,
            number_inputs: [0, 1, 2].map(|_| TextEdit::new("")),
            wording: None,
            ranging: None,
            field_drag: None,
            field_geometry: Default::default(),
            look: None,
            heard: None,
            elsewhere: false,
            organizing: false,
            draft: Default::default(),
            calendar_day: rules::dates::now().floor() as i64,
            rule_tint: Tint::Red,
            sift: Default::default(),
            inspector: false,
            inspector_arrange: Default::default(),
            images: Default::default(),
            arriving: vec![],
            excel: Default::default(),
            fading: None,
            menu: None,
            menus: Default::default(),
            drag_origins: vec![],
            panning: false,
            pressing: false,
            displaced: false,
            drilling: None,
            anchor: None,
            touched: None,
            guides: vec![],
            snapped: [0.0; 2],
            viewport: [0.0; 2],
            resizing: None,
            put_away: (vec![], (0, Pos::new(0, 0)), None),
            pull: None,
            moving: None,
            stuck: None,
            choosing: None,
            carrying: None,
            renaming: None,
            title: TextEdit::new(""),
            dots: view::dot_tile(),
            editing: None,
            input: TextEdit::new(""),
            autocompleting: true,
            spelling: Default::default(),
            completion: Default::default(),
            fresh: false,
            replacing: false,
            assist: Default::default(),
            functions: None,
            chart_data: None,
            picking: None,
            tab_run: None,
            rows_held: None,
            entry: None,
        }
    }

    fn project(&self) -> &Project {
        &self.projects[self.current]
    }

    fn project_mut(&mut self) -> &mut Project {
        self.changed();
        &mut self.projects[self.current]
    }

    /// Says what a command did, in the footer and aloud to a screen reader.
    fn say(&mut self, message: String, tx: &mut Tx) {
        self.notices.remember(message.clone());
        tx.announce(message.clone(), rune::LiveRegion::Polite);
        let duration = notices::duration(&message);
        self.said = Some(Said {
            message,
            until: tx.clock() + duration,
            place: history::Place::of(self.project()),
            waits: self.footer_taken(),
        });
    }

    /// Whether the footer shows something else than what just happened.
    fn footer_taken(&self) -> bool {
        self.name_error().is_some()
            || self.notice.is_some()
            || self.duplicates.is_some()
            || self.splitting.is_some()
            || self.renaming.is_some()
            || self.resizing.is_some()
            || !self.drag_origins.is_empty()
            || self.pull.is_some()
            || self.moving.is_some()
            || self.slider_drag.is_some()
            || self.carrying.is_some()
            || self.editing.is_some()
            || self.captioning.is_some()
            || self.sizing.is_some()
            || self.number_draft.is_some()
            || self.chart_data.is_some()
    }

    fn hush(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let taken = self.footer_taken();
        let place = history::Place::of(self.project());
        let Some(said) = &mut self.said else {
            return false;
        };
        if self.notices.panel.is_some() {
            said.waits = true;
            return false;
        }
        if said.waits {
            if !taken {
                (said.waits, said.until, said.place) =
                    (false, clock + notices::duration(&said.message), place);
            }
            return !taken;
        }
        let moved = said.place != place;
        if moved || self.editing.is_some() || self.renaming.is_some() || clock >= said.until {
            self.said = None;
            return true;
        }
        tx.wake_at(said.until);
        false
    }

    fn toggle_sidebar(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        if tx.text_focused() && self.editing.is_none() && !self.go_on_typing(tx) {
            tx.blur();
        }
        self.sidebar = !self.sidebar;
        self.changed();
        tx.instant();
    }

    fn focus_search(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        if self.is_typing() {
            self.finish(true, tx);
            tx.focus("canvas-search", false);
        }
    }

    fn switch_project(&mut self, index: usize, tx: &mut Tx) {
        if self.scripts.editor.is_some() {
            self.close_script(tx);
        }
        self.end_rename(true);
        self.finish(true, tx);
        self.find = Default::default();
        self.chart_data = None;
        self.tab_run = None;
        self.current = index;
        self.projects[index].ensure_calculated();
        self.changed();
        self.notice = None;
        self.said.take_if(|said| !said.waits);
        tx.blur();
        tx.instant();
    }

    fn new_project(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        self.add_project(self.new_project_name(), tx);
        self.rename_project(tx);
    }

    fn new_project_name(&self) -> String {
        (1..)
            .map(|n| format!("Canvas {n}"))
            .find(|name| !self.projects.iter().any(|p| names::same(&p.name, name)))
            .unwrap()
    }

    fn add_project(&mut self, name: String, tx: &mut Tx) {
        let table = self.settings.values.blank("Table1");
        self.open_new(Project::new(name, vec![table]), tx);
        self.reset_layout();
    }

    fn open_new(&mut self, project: Project, tx: &mut Tx) {
        self.search.clear();
        self.projects.push(project);
        self.switch_project(self.projects.len() - 1, tx);
        self.sidebar = true;
        tx.scroll_key_to(format!("project-{}", self.current), 0.0);
    }

    fn raise(&mut self, i: usize) {
        self.tab_run = None;
        let p = self.project_mut();
        p.order.retain(|id| *id != i);
        p.order.push(i);
    }

    fn new_table_name(&self) -> String {
        self.project().new_table_name()
    }

    fn add_table(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        if self.project().free_columns() < self.settings.values.cols {
            return;
        }
        let mut table = self.settings.values.blank(&self.new_table_name());
        let i = self.project().tables.len();
        table.tint = Table::tint_for(i);
        self.deselect_chart(tx);
        table.position.set(
            self.project()
                .place_object(table.size(), self.world_viewport()),
        );
        let p = self.project_mut();
        p.push_table(table);
        p.order.push(i);
        p.selected.clear();
        p.far = None;
        p.active = (i, Pos::new(0, 0));
        p.recalculate();
        tx.blur();
        tx.instant();
    }

    fn begin_rename(&mut self, i: usize, tx: &mut Tx) {
        self.deselect_chart(tx);
        self.raise(i);
        self.rename(Rename::Table(i), tx);
    }

    fn rename_project(&mut self, tx: &mut Tx) {
        self.search.clear();
        self.rename(Rename::Project, tx);
    }

    fn rename(&mut self, target: Rename, tx: &mut Tx) {
        let locked = match target {
            Rename::Table(i) => self.project().tables[i].locked,
            Rename::Chart(i) => self.project().charts[i].locked,
            _ => false,
        };
        if self.refuse_locked(locked, tx) {
            return;
        }
        self.end_rename(true);
        self.finish(true, tx);
        self.renaming = Some(target);
        let name = match target {
            Rename::Project => self.project().name.clone(),
            Rename::Table(i) => self.project().tables[i].name.clone(),
            Rename::Chart(i) => self.project().chart_title(i),
            Rename::Axis(id, side) => self.axis_value(id, side),
            Rename::AxisTitle(id, y) => self.axis_title(id, y),
        };
        self.title = TextEdit::new(name);
        self.title.set_selection(0, self.title.text.len());
        tx.focus(target.key(), false);
        tx.instant();
    }

    fn name_error(&self) -> Option<&'static str> {
        let target = self.renaming?;
        if let Rename::Axis(id, side) = target {
            return self.axis_error(id, side);
        }
        if let Rename::AxisTitle(id, _) = target {
            return self
                .axis_chart(id)
                .is_none()
                .then_some("This chart changed. Open its axis settings again.");
        }
        let name = self.title.text.trim();
        if let Rename::Chart(_) = target {
            // Without a title of its own, a chart has the name of its table.
            return None;
        }
        if name.is_empty() {
            return Some("Enter a name.");
        }
        let duplicate = match target {
            Rename::Project => self
                .projects
                .iter()
                .enumerate()
                .any(|(j, p)| j != self.current && names::same(&p.name, name)),
            Rename::Table(i) => return self.project().table_name_error(i, name),
            Rename::Chart(_) | Rename::Axis(..) | Rename::AxisTitle(..) => false,
        };
        duplicate.then_some("That name is already in use. Choose another name.")
    }

    fn end_rename(&mut self, commit: bool) {
        let Some(target) = self.renaming else { return };
        self.spelling.document = false;
        let valid = self.name_error().is_none();
        self.renaming = None;
        if commit && valid {
            self.name(target);
            self.changed();
            // What comes next is a step of its own.
            self.record();
        }
    }

    /// Gives this the name that was typed.
    fn name(&mut self, target: Rename) {
        if let Rename::Axis(id, side) = target {
            self.set_axis(id, side);
            return;
        }
        if let Rename::AxisTitle(id, y) = target {
            self.set_axis_title(id, y);
            return;
        }
        let new = self.title.text.trim();
        let project = &mut self.projects[self.current];
        let i = match target {
            Rename::Table(i) => i,
            Rename::Project => return project.name = new.to_owned(),
            Rename::Chart(i) => {
                let new = Some(new).filter(|new| !new.is_empty() && *new != project.chart_title(i));
                let empty = self.title.text.trim().is_empty();
                if let Some(chart) = project.charts.get_mut(i).filter(|_| new.is_some() || empty) {
                    chart.title = new.map(str::to_owned);
                }
                return;
            }
            Rename::Axis(..) | Rename::AxisTitle(..) => return,
        };
        project.rename_table(i, new);
    }

    fn rename_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        match ev.key {
            Key::Escape => self.end_rename(false),
            Key::Enter | Key::Tab => {
                if let Some(message) = self.name_error() {
                    if matches!(
                        self.renaming,
                        Some(Rename::Axis(..) | Rename::AxisTitle(..))
                    ) {
                        tx.announce(message, rune::LiveRegion::Assertive);
                    }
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

    fn raw(&self) -> Cow<'_, str> {
        let p = self.project();
        let (sheet, at) = (&p.tables[p.active.0].sheet, p.cell());
        editable(sheet.input(at), sheet.style(at).format)
    }

    fn begin(&mut self, place: Place, typed: Option<&str>, tx: &mut Tx) {
        if !self.project().active_visible() || self.is_fixed(tx) {
            return;
        }
        let place = if self.project().zoom < layout::GRID_ZOOM {
            Place::Bar
        } else {
            place
        };
        if place == Place::Cell {
            let p = self.project();
            self.reveal_cell(p.active.0, p.cell());
        }
        self.end_rename(true);
        let starting = self.editing.is_none();
        if starting {
            self.replacing = typed.is_some();
            self.spelling.document = false;
            self.project_mut().select_cell();
            let text = typed.map_or_else(|| self.raw(), Cow::Borrowed).into_owned();
            self.input = TextEdit::new(text);
            self.input.set_caret(self.input.text.len());
            self.assist = Default::default();
            self.completion = Default::default();
        }
        self.fresh = typed.is_some();
        self.editing = Some(place);
        tx.focus(place.key(), false);
        if starting && typed.is_some() {
            self.complete_text(tx);
        }
        tx.instant();
    }

    fn write(&mut self, text: &str) {
        if self.project().tables[self.project().active.0].locked {
            self.notice = Some(locks::LOCKED);
            return;
        }
        Self::write_in(self.project_mut(), text);
    }

    fn write_in(project: &mut Project, text: &str) {
        let (i, p, ranges) = (project.active.0, project.cell(), project.ranges());
        let table = &mut project.tables[i];
        if text.is_empty() {
            for range in ranges {
                for at in table.sheet.filled(range) {
                    if table.visible(at) {
                        table.sheet.clear(Rect::cell(at));
                    }
                }
            }
        } else if table.visible(p) {
            let blank = table.before_entry([p.row]);
            table.sheet.enter(p, text);
            table.after_entry(blank, |_| false);
        } else {
            return;
        }
        project.recalculate();
    }

    fn finish(&mut self, commit: bool, tx: &mut Tx) {
        self.spelling.document = false;
        self.fading = None;
        self.number_open = None;
        self.end_custom_format(commit, tx);
        self.end_number_field(commit, tx);
        self.completion = Default::default();
        self.end_caption(commit);
        self.end_size(commit, tx);
        self.end_range(commit, tx);
        self.end_note();
        self.end_text(tx);
        if self.editing.take().is_none() {
            return;
        }
        let replacing = std::mem::take(&mut self.replacing);
        if commit && (replacing || self.raw() != self.input.text) {
            self.history.name = Some("Typing".into());
            let plain = self.project().style().format == Format::Text;
            let text = match self.input.text.as_str() {
                text if plain => text.into(),
                text => names::tidy(text),
            };
            self.write(&text);
            // An action that also finishes an edit is a separate step.
            self.record();
        }
        self.picking = None;
        tx.blur();
        tx.instant();
    }

    fn select_all_tables(&mut self, tx: &mut Tx) {
        self.deselect_chart(tx);
        self.end_rename(true);
        self.finish(true, tx);
        let p = self.project_mut();
        p.far = None;
        p.selected = (0..p.tables.len()).collect();
        tx.instant();
    }

    /// Whether someone types in a cell, a note or a text box.
    fn is_typing(&self) -> bool {
        if self.custom_format.is_some() {
            return true;
        }
        if self.ranging.is_some() {
            return true;
        }
        self.editing.is_some()
            || self.noting.is_some()
            || self.wording.is_some()
            || self.captioning.is_some()
            || self.sizing.is_some()
            || self.number_draft.is_some()
    }

    fn command_blocked(&self) -> bool {
        self.notices.panel.is_some()
            || self.busy()
            || self.pressing
            || self.panning
            || self.find.visible
    }

    /// Whether someone is naming, dragging or choosing something.
    fn busy(&self) -> bool {
        if self.settings.panel.is_some() {
            return true;
        }
        #[cfg(target_os = "macos")]
        if self.printing.is_some() {
            return true;
        }
        self.splitting.is_some()
            || self.scripts.editor.is_some()
            || self.renaming.is_some()
            || self.resizing.is_some()
            || self.pull.is_some()
            || self.moving.is_some()
            || self.carrying.is_some()
            || self.menu.is_some()
            || self.functions.is_some()
            || self.slider_drag.is_some()
            || self.fading.is_some()
            || self.quick.is_some()
            || self.shortcuts.is_some()
            || self.script_guide.is_some()
            || self.templates.is_some()
            || !self.drag_origins.is_empty()
            || self.drilling.is_some()
            || self.field_drag.is_some()
    }

    fn key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.script_guide.is_some() {
            return script_guide::key(self, ev, tx);
        }
        if self.templates.is_some() {
            return templates::key(self, ev, tx);
        }
        if self.splitting.is_some() {
            return false;
        }
        if self.agents.visible {
            return false;
        }
        if self.scripts.editor.is_some() {
            return self.script_key(ev, tx);
        }
        if self.script_shortcut(ev, tx) {
            return true;
        }
        #[cfg(target_os = "macos")]
        if self.google.open {
            // Rune handles dialog focus, activation and Escape.
            return false;
        }
        if self.pressing
            || self.panning
            || self.resizing.is_some()
            || self.pull.is_some()
            || !self.drag_origins.is_empty()
        {
            return ev.key == Key::Tab;
        }
        if ev.key == Key::Command(';') && !ev.mods.alt && !ev.mods.ctrl {
            self.act("spelling-next", tx);
            return true;
        }
        if self.command_blocked() {
            return false;
        }
        if !self.project().mixed.is_empty()
            && !tx.text_focused()
            && !(ev.mods.cmd || ev.mods.ctrl)
            && let Some((dx, dy)) = grid::arrow(&ev.key)
        {
            let step = if ev.mods.shift { 10.0 } else { 1.0 };
            self.nudge_mixed([dx as f32 * step, dy as f32 * step], tx);
            return true;
        }
        if !self.project().mixed.is_empty() && !tx.text_focused() {
            if matches!(ev.key, Key::Command('c' | 'x' | 'd' | 'v'))
                && (ev.mods.shift || ev.mods.alt || ev.mods.ctrl)
            {
                self.unavailable_mixed(tx);
                return true;
            }
            let id = match ev.key {
                Key::Delete | Key::Backspace => Some("delete"),
                Key::Command('c') => Some("copy"),
                Key::Command('x') => Some("cut"),
                Key::Command('d') => Some("duplicate"),
                Key::Command('v') => Some("paste"),
                Key::Enter => {
                    self.unavailable_mixed(tx);
                    return true;
                }
                _ => None,
            };
            if let Some(id) = id {
                self.act(id, tx);
                return true;
            }
        }
        if (ev.key == Key::ContextMenu || ev.key == Key::Function(10) && ev.mods.shift)
            && let Some(id) = tx
                .focused()
                .and_then(|key| key.strip_prefix("canvas-open-"))
                .and_then(|id| Uuid::parse_str(id).ok())
            && let Some(i) = self.projects.iter().position(|p| p.id == id)
        {
            self.canvas_menu(id, format!("project-{i}"), tx);
            return true;
        }
        if ev.key == Key::Command('l') && !ev.mods.shift {
            let id = if ev.mods.alt || !self.can_lock(true) {
                "unlock"
            } else {
                "lock"
            };
            self.act(id, tx);
            return true;
        }
        if ev.mods.shift
            && let Key::Command(c @ ('f' | 'b')) = ev.key
        {
            let id = match (c, ev.mods.alt) {
                ('f', false) => "bring-front",
                ('f', true) => "bring-forward",
                ('b', false) => "send-back",
                _ => "send-backward",
            };
            self.act(id, tx);
            self.go_on_typing(tx);
            return true;
        }
        if ev.key == Key::Escape
            && tx.focus_within("inspector-content")
            && !tx.text_focused()
            && !self.is_typing()
        {
            tx.blur();
            tx.instant();
            return true;
        }
        if ev.key == Key::Function(6) && !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt) {
            self.focus_inspector(tx);
            return true;
        }
        if ev.key == Key::Function(5) && ev.mods.ctrl {
            tx.focus_next_in("toolbar", true);
            return true;
        }
        if ev.mods.ctrl
            && !(ev.mods.cmd || ev.mods.alt || ev.mods.shift)
            && (ev.key == Key::Command('`') || matches!(&ev.key, Key::Text(t) if t == "`"))
        {
            self.act("show-formulas", tx);
            return true;
        }
        if ev.mods.alt
            && let Key::Command(c) = ev.key
        {
            // Option gives a letter another meaning.
            let id = match c {
                'i' => "inspector",
                #[cfg(target_os = "macos")]
                'a' => "assistant",
                'f' => "find-replace",
                'm' => "note",
                'c' => "copy-style",
                'v' => "paste-style",
                'o' => "open-link",
                _ => return false,
            };
            self.act(id, tx);
            return true;
        }
        if ev.key == Key::Command('o') && !ev.mods.shift {
            self.act("open", tx);
            return true;
        }
        if let Key::Command(c @ ('f' | 'g' | 'k')) = ev.key {
            let id = match (c, ev.mods.shift) {
                ('f', _) => "find",
                ('g', false) => "find-next",
                ('g', true) => "find-previous",
                ('k', true) => "add-chart",
                _ => "quick",
            };
            self.act(id, tx);
            return true;
        }
        #[cfg(target_os = "macos")]
        if ev.key == Key::Command('p') && !(ev.mods.shift || ev.mods.ctrl || ev.mods.alt) {
            self.act("print", tx);
            return true;
        }
        if ev.key == Key::Command(',') && !(ev.mods.shift || ev.mods.ctrl || ev.mods.alt) {
            self.act("settings", tx);
            return true;
        }
        if ev.key == Key::Command('e') && ev.mods == (Mods::CMD | Mods::SHIFT) {
            self.act("share", tx);
            return true;
        }
        if self.editing.is_some() || tx.text_focused() {
            return false;
        }
        if self.overview_key(ev, tx) {
            return true;
        }
        if tx
            .focused()
            .is_none_or(|key| key == "canvas" || key.starts_with("table-"))
            && self.number_key(ev, tx)
        {
            return true;
        }
        if (ev.key == Key::Enter || matches!(&ev.key, Key::Text(text) if text == " "))
            && let Some(group) = match tx.focused() {
                Some("insert") => Some("Insert"),
                Some("arrange") => Some("Arrange"),
                Some("quick") => Some("More"),
                _ => None,
            }
        {
            self.toolbar_menu(group, tx);
            return true;
        }
        if (ev.key == Key::ContextMenu || ev.key == Key::Function(10) && ev.mods.shift)
            && !self.project().cells_selected()
            && !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt)
            && tx.focused().is_none()
        {
            let p = self.project();
            let (id, chart) = match p.chart {
                Some(i) => (p.charts[i].id, true),
                None => (p.tables[*p.selected.last().unwrap()].id, false),
            };
            self.object_menu(p.id, id, chart, tx);
            return true;
        }
        if (ev.key == Key::ContextMenu || ev.key == Key::Function(10) && ev.mods.shift)
            && self.project().cells_selected()
            && !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt)
            // A button that has the keyboard has a menu of its own.
            && tx.focused().is_none_or(|key| key.starts_with("table-") && !key.contains("-add-"))
        {
            let p = self.project();
            let (i, at) = p.active;
            let target = match p.whole() {
                _ if p.one_cell() && !p.range().is_single() => commands::Target::Cell(at),
                _ if p.one_cell()
                    && p.cell_link(i, at).is_some()
                    && tx
                        .focused()
                        .is_none_or(|key| key == format!("table-{i}-{at}")) =>
                {
                    commands::Target::Cell(at)
                }
                [true, _] => commands::Target::Column(at.col),
                [_, true] => commands::Target::Row(at.row),
                _ => commands::Target::Cell(at),
            };
            self.heading_menu(i, target, tx);
            return true;
        }
        // A button may have taken the keyboard. What is typed next still belongs to the text.
        if self.type_on(ev, tx) {
            return true;
        }
        if Self::canvas_keyboard(tx)
            && !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt)
            && self.object_key(ev, tx)
        {
            return true;
        }
        if Self::canvas_keyboard(tx) && self.chart_key(ev, tx) {
            return true;
        }
        if let Key::Command(c) = ev.key {
            let p = self.project();
            let styled = p.cells_selected() || p.words().is_some();
            match c {
                'z' => self.undo(ev.mods.shift, tx),
                't' if ev.mods.shift => self.act("total-sum", tx),
                'a' => self.select_all(tx),
                'x' if ev.mods.shift && self.project().cells_selected() => {
                    self.format("strike", tx)
                }
                'c' | 'x' if self.project().cells_selected() => self.copy(c == 'x', tx),
                'c' | 'x' if !self.project().selected.is_empty() => self.copy_tables(c == 'x', tx),
                'c' | 'x' if self.project().chart.is_some() && !(ev.mods.shift || ev.mods.ctrl) => {
                    if self.chart_data.is_some() {
                        self.refuse(
                            "Finish or cancel Edit Data before copying or cutting this chart.",
                            tx,
                        );
                    } else {
                        self.notice = None;
                        self.copy_mixed(c == 'x', tx)
                    }
                }
                'd' if !self.project().cells_selected() => self.duplicate_objects(tx),
                'v' if ev.mods.shift && self.project().cells_selected() => self.paste_values(tx),
                'v' if !ev.mods.shift => {
                    if !self.paste_copied_blank(tx) {
                        tx.request_paste();
                    }
                }
                'b' if styled => self.format("bold", tx),
                'i' if styled => self.format("italic", tx),
                'u' if styled => self.format("underline", tx),
                'n' => self.new_project(tx),
                '-' | '_' => self.zoom(Zoom::Out, tx),
                '=' | '+' => self.zoom(Zoom::In, tx),
                '0' => self.zoom(Zoom::Actual, tx),
                '9' => self.zoom(Zoom::Fit, tx),
                '\\' => self.toggle_sidebar(tx),
                _ => return false,
            }
            return true;
        }
        if ev.mods.cmd
            && ev.mods.ctrl
            && !(ev.mods.shift || ev.mods.alt)
            && let Some(delta) = grid::arrow(&ev.key)
        {
            let id = match delta {
                (-1, _) => "move-cols-left",
                (1, _) => "move-cols-right",
                (_, -1) => "move-rows-up",
                _ => "move-rows-down",
            };
            self.act(id, tx);
            return true;
        }
        if ev.mods.cmd
            && self.project().cells_selected()
            && let Some(delta) = grid::arrow(&ev.key)
        {
            self.jump(delta, ev.mods.shift);
            return true;
        }
        if ev.mods.cmd || ev.mods.ctrl {
            return false;
        }
        if ev.mods.alt
            && let Some(delta) = grid::arrow(&ev.key)
        {
            self.act(
                match delta {
                    (0, -1) => "row-above",
                    (0, _) => "row-below",
                    (-1, _) => "col-left",
                    _ => "col-right",
                },
                tx,
            );
            return true;
        }
        if !Self::canvas_keyboard(tx) {
            return false;
        }
        if ev.key == Key::Escape {
            self.project_mut().mixed.clear();
            self.clip = None;
            self.notice = None;
            let p = self.project_mut();
            p.selected.clear();
            p.far = None;
            p.keep_heading(false);
            return true;
        }
        if !self.project().selected.is_empty() {
            match &ev.key {
                Key::Backspace | Key::Delete => self.delete_tables(tx),
                key => match grid::arrow(key) {
                    Some(delta) => self.nudge_tables(delta, ev.mods.shift, tx),
                    None => return false,
                },
            }
            return true;
        }
        if !self.project().cells_selected() || !self.project().active_visible() {
            return false;
        }
        if self.control_key(ev, tx) {
            return true;
        }
        match &ev.key {
            Key::Text(t) if !t.chars().any(char::is_control) => {
                self.begin(Place::Cell, Some(t), tx)
            }
            Key::Enter | Key::Function(2) => self.begin(Place::Cell, None, tx),
            Key::Backspace | Key::Delete => {
                if !self.is_fixed(tx) {
                    self.write("");
                }
            }
            Key::Tab => self.tab(ev.mods.shift, tx),
            Key::Up | Key::Down
                if !ev.mods.shift && self.step_to_summary(ev.key == Key::Down, tx) => {}
            _ => match grid::arrow(&ev.key) {
                Some(delta) => self.step(delta, ev.mods.shift),
                None => return false,
            },
        }
        true
    }

    fn edit_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.completion_key(ev) {
            return true;
        }
        if self.suggest_key(ev, tx) {
            return true;
        }
        let entry = self.fresh && !self.input.text.starts_with('=');
        if let Some(delta) = grid::arrow(&ev.key).filter(|_| entry && ev.mods == Mods::default()) {
            // Not on from a row that went to its group, to one that isn't meant.
            if !self.finish_in_group(tx) || delta.1 == 0 {
                self.step(delta, false);
            }
            return true;
        }
        match ev.key {
            Key::Escape => self.finish(false, tx),
            // A new line within the cell.
            Key::Enter if (ev.mods.alt || ev.mods.cmd) && !self.input.text.starts_with('=') => {
                self.input.insert("\n");
                self.fresh = false;
            }
            Key::Enter => self.enter(ev.mods.shift, tx),
            Key::Tab => self.tab(ev.mods.shift, tx),
            _ => return false,
        }
        true
    }
}
