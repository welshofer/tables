//! Tables: a small, quick spreadsheet.

#![forbid(unsafe_code)]

mod actions;
#[cfg(unix)]
mod agent;
mod app;
#[cfg(not(target_arch = "wasm32"))]
mod canvas;
mod chart;
#[cfg(unix)]
mod connect;
mod edit;
mod engine;
mod find;
#[cfg(target_os = "macos")]
mod google;
mod grid;
#[cfg(unix)]
mod mcp;
mod quick;
mod samples;
mod store;
mod swipe;
#[cfg(not(target_arch = "wasm32"))]
mod sync;
mod theme;
mod ui;
#[cfg(test)]
mod ui_tests;
#[cfg(unix)]
mod update;

use app::App;
use rune::{AppSpec, Titlebar, Tx};
#[cfg(not(target_arch = "wasm32"))]
use rune::{MenuItem, Shortcut};

fn spec(init: fn() -> App) -> AppSpec<App> {
    AppSpec {
        min_size: Some((720.0, 420.0)),
        families: if cfg!(target_os = "macos") {
            ("system-ui", "ui-monospace")
        } else {
            ("Inter", "ui-monospace")
        },
        poll: Some(App::poll),
        on_key: Some(App::key),
        ..AppSpec::new(app::APP_NAME, (1180.0, 760.0), init, ui::view)
    }
}

fn build(init: fn() -> App) -> rune::App<App> {
    let app = rune::App::new(spec(init))
        .transparent(cfg!(target_os = "macos"))
        .titlebar(Titlebar::new(ui::BAR_H))
        .on_popup_menu(|s: &mut App, request, _| s.menu = Some(request))
        .on_close(leave)
        .on_quit(leave);
    #[cfg(target_os = "macos")]
    let app = app
        .on_close_request(|s, tx| {
            if s.can_leave(tx) {
                rune::CloseResponse::Close
            } else {
                rune::CloseResponse::Defer
            }
        })
        .on_quit_request(|s, tx| {
            if s.can_leave(tx) {
                rune::QuitResponse::Quit
            } else {
                rune::QuitResponse::Defer
            }
        });
    #[cfg(not(target_arch = "wasm32"))]
    let app = menus().into_iter().fold(app, rune::App::menu_item);
    app
}

/// Keeps everything typed so far before the window goes.
fn leave(s: &mut App, tx: &mut Tx) {
    s.settle(tx);
    store::Workspace {
        table: s.doc().id.clone(),
        sidebar: s.sidebar,
        zoom: s.zoom,
    }
    .save(&mut s.prefs);
    #[cfg(not(target_arch = "wasm32"))]
    s.flush();
}

/// The Mac menu bar. Undo, Cut, Copy, Paste and Select All are in the standard Edit menu, which
/// sends the same keys the grid listens for.
#[cfg(not(target_arch = "wasm32"))]
fn menus() -> Vec<MenuItem<App>> {
    macro_rules! item {
        ($menu:literal, $title:literal, $id:literal) => {
            MenuItem::new($title, |s: &mut App, tx: &mut Tx| {
                s.command($id, tx);
            })
            .id($id)
            .menu($menu)
        };
        ($menu:literal, $title:literal, $id:literal, $keys:literal) => {{
            let item = item!($menu, $title, $id);
            match $keys.parse::<Shortcut>() {
                Ok(keys) => item.key_equivalent(keys),
                Err(_) => item,
            }
        }};
    }
    let items = vec![
        item!("File", "New Table", "new", "cmd+n"),
        item!("File", "New from Template…", "templates", "cmd+shift+n"),
        item!("File", "Save", "save", "cmd+s"),
        item!("File", "Import CSV…", "import", "cmd+o"),
        #[cfg(target_os = "macos")]
        item!("File", "Open Google Sheet…", "google"),
        item!("File", "Export CSV…", "export", "cmd+shift+e"),
        item!("File", "Export Selection as CSV…", "export-selection"),
        item!("File", "Export Chart as SVG…", "export-chart"),
        MenuItem::separator().menu("File"),
        item!("File", "Keep Tables in Folder…", "folder"),
        item!("File", "Connect Claude or ChatGPT…", "agents"),
        item!("Format", "Bold", "bold", "cmd+b"),
        item!("Format", "Italic", "italic", "cmd+i"),
        MenuItem::separator().menu("Format"),
        item!("Format", "Automatic", "auto"),
        item!("Format", "Number", "number"),
        item!("Format", "Currency", "currency"),
        item!("Format", "Percent", "percent"),
        item!("Format", "Date", "date"),
        item!("Format", "Plain Text", "text"),
        item!("Table", "Insert Row Above", "row-above"),
        item!("Table", "Insert Row Below", "row-below"),
        item!("Table", "Insert Column Before", "col-left"),
        item!("Table", "Insert Column After", "col-right"),
        item!("Table", "Fit Selected Columns", "fit-columns"),
        MenuItem::separator().menu("Table"),
        item!("Table", "Delete Rows", "delete-rows"),
        item!("Table", "Delete Columns", "delete-cols"),
        MenuItem::separator().menu("Table"),
        item!("Table", "Sort Ascending", "sort-up"),
        item!("Table", "Sort Descending", "sort-down"),
        item!("Table", "Fill Down", "fill-down", "cmd+d"),
        item!("Table", "Fill Right", "fill-right", "cmd+r"),
        item!("Table", "Show or Hide Chart", "chart", "cmd+shift+k"),
        item!("Table", "Go to Cell…", "go-to", "cmd+l"),
        item!("Table", "Select Data", "select-data", "cmd+shift+a"),
        item!("Table", "Select Rows", "select-rows"),
        item!("Table", "Select Columns", "select-cols"),
        item!("Edit", "Find in Table…", "find", "cmd+f"),
        item!("Edit", "Find Next", "find-next", "cmd+g"),
        item!("Edit", "Find Previous", "find-previous", "cmd+shift+g"),
        item!("Edit", "Paste Values", "paste-values", "cmd+shift+v"),
        item!("View", "Show or Hide Sidebar", "sidebar", "cmd+\\"),
        item!("View", "Quick Actions…", "quick", "cmd+k"),
        MenuItem::separator().menu("View"),
        item!("View", "Zoom In", "zoom-in", "cmd+="),
        item!("View", "Zoom Out", "zoom-out", "cmd+-"),
        item!("View", "Actual Size", "zoom-reset", "cmd+0"),
    ];
    #[cfg(unix)]
    if cfg!(target_os = "macos") && !app::PERSONAL {
        // Without a menu named, it goes under About in the app's own.
        let updates = MenuItem::new("Check for Updates…", |s: &mut App, _| s.updates.check());
        return std::iter::once(updates).chain(items).collect();
    }
    items
}

#[cfg(unix)]
fn app_bundle(exe: &std::path::Path) -> Option<&std::path::Path> {
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
}

#[cfg(not(target_arch = "wasm32"))]
fn opens_canvas(first: Option<&str>) -> bool {
    match first {
        Some("--canvas") => true,
        Some("--classic" | "mcp") => false,
        #[cfg(unix)]
        Some(mcp::BEHIND) => false,
        _ => app::PERSONAL,
    }
}

#[cfg(all(test, target_os = "macos", feature = "personal"))]
#[test]
fn finder_and_previews_open_canvas_but_background_agents_open_classic() {
    assert!(opens_canvas(None));
    assert!(opens_canvas(Some("--tree")));
    assert!(opens_canvas(Some("--canvas")));
    assert!(!opens_canvas(Some("--classic")));
    assert!(!opens_canvas(Some(mcp::BEHIND)));
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    #[cfg(not(target_arch = "wasm32"))]
    if opens_canvas(std::env::args().nth(1).as_deref()) {
        #[cfg(target_os = "macos")]
        if !rune::is_headless()
            && std::env::current_exe().is_ok_and(|exe| app_bundle(&exe).is_none())
            && let Err(error) = rune::set_app_icon(include_bytes!("../assets/icon.png").as_slice())
        {
            eprintln!("Couldn’t set the Canvas Dock icon: {error}");
        }
        return canvas::run();
    }
    let app = build(App::launch);
    #[cfg(not(target_arch = "wasm32"))]
    let app = {
        let handle = app.handle();
        app.on_ready(move |_| {
            sync::start(handle.clone());
            #[cfg(unix)]
            {
                mcp::listen(&agent::SERVICE, agent::answer, handle.clone());
                connect::start(handle.clone());
                if cfg!(target_os = "macos") && !app::PERSONAL {
                    update::start(handle.clone());
                }
            }
        })
    };
    #[cfg(unix)]
    let app = {
        if std::env::args().any(|a| a == mcp::BEHIND) {
            app.open_inactive()
        } else {
            app
        }
    };
    app.run();
}

/// Serves tables to a local agent over standard input and output, if that is what the program
/// was started for: `tables --canvas mcp`, or `tables mcp` for the single-table editor. That one
/// keeps its words, so agents connected to it never find themselves in other tables.
/// Also handles the Canvas shell commands before normal startup.
#[cfg(unix)]
pub fn serve_mcp() -> bool {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--canvas", "mcp", ..] => mcp::serve(&canvas::SERVICE),
        ["--canvas", command, ..]
            if !matches!(
                command,
                mcp::BEHIND | "--script" | "--snap" | "--tree" | "--settle"
            ) && (command == "--help" || !command.starts_with('-') || !rune::is_headless()) =>
        {
            std::process::exit(canvas::cli::run(&args[1..]));
        }
        ["mcp", ..] | ["--classic", "mcp", ..] => mcp::serve(&agent::SERVICE),
        _ => return false,
    }
    true
}
