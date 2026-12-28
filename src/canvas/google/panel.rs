//! Browse the spreadsheets shared with Tables, without opening the Google Picker again.

use super::{Action, account::OTHER_ACCOUNT, api, review};
use crate::canvas::Canvas;
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{
    Align, Color, Cursor, El, GrowthSpec, Icon, Key, KeyEvent, Pixels, ScrollSpec, Tx, col, el,
    icon, row, text, text_input,
};
use rune_kit::ScrollBar;
use std::rc::Rc;
use std::sync::LazyLock;

static SIGN_IN: LazyLock<Pixels> = LazyLock::new(|| {
    let image = rune::image::png_rgba8(include_bytes!("../../../assets/google-sign-in.png"))
        .expect("bundled Sign in with Google button");
    Pixels::from_rgba(image.width(), image.height(), image.into_raw())
});
static GRID: Icon = Icon::svg(
    "spreadsheet",
    r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5"><rect x="2.5" y="3" width="15" height="14" rx="2"/><path d="M2.5 8h15M2.5 12.5h15M8 8v9"/></svg>"#,
);

fn import_summary(tabs: usize) -> String {
    if tabs == 1 {
        "Import this tab as one table on one canvas.".into()
    } else {
        format!("Import all {tabs} tabs as {tabs} tables on one canvas.")
    }
}

pub(in crate::canvas) fn sidebar(s: &Canvas, t: &Theme) -> El {
    let account = s.google.account.as_deref();
    let status = match s.google.busy {
        Some(Action::Import) => Some("Importing…"),
        Some(Action::Update) => Some("Updating…"),
        Some(Action::Send) => Some("Sending…"),
        _ if s.google.error == Some(api::SIGN_IN) => Some("Sign in again"),
        _ if s.google.error.is_some() => Some("Needs attention"),
        _ if account.is_some() => Some("Browse spreadsheets"),
        _ => None,
    };
    col()
        .w_full()
        .child(el().w_full().h(1.0).fill(t.edge))
        .child(
            row()
                .key("google-settings")
                .role("button")
                .label("Open Google Sheets")
                .help(account.unwrap_or("Open Google Sheets"))
                .focusable(true)
                .mx(10.0)
                .my(8.0)
                .h(if status.is_some() { 42.0 } else { 32.0 })
                .px(10.0)
                .gap(8.0)
                .items_center()
                .radius(7.0)
                .hover(t.hover)
                .press(t.press)
                .cursor(Cursor::Pointer)
                .child(icon(&icons::CLOUD, 17.0).color(t.muted))
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(text("Google Sheets").font(font(13.0, 500.0)).color(t.text))
                        .children(status.map(|message| {
                            text(message).font(font(11.5, 400.0)).color(t.secondary)
                        })),
                )
                .on_press(Canvas::google_open),
        )
}

pub(super) fn button(t: &Theme, key: &str, label: &str, primary: bool) -> El {
    let button = el().key(key);
    // Return presses the one that stands out.
    let button = match primary {
        true => button.default_button(),
        false => button,
    };
    button
        .role("button")
        .label(label)
        .focusable(true)
        .h(30.0)
        .px(12.0)
        .center()
        .radius(7.0)
        .fill(if primary { t.accent } else { t.field })
        .cursor(Cursor::Pointer)
        .hover(t.hover)
        .press(t.press)
        .child(text(label).font(font(13.0, 550.0)).color(if primary {
            t.on_accent
        } else {
            t.text
        }))
}

fn action(t: &Theme, key: &str, label: &str, primary: bool, action: Action) -> El {
    button(t, key, label, primary)
        .on_press(move |s: &mut Canvas, tx: &mut Tx| s.google_action(action, tx))
}

fn sign_in(t: &Theme) -> El {
    el().key("google-sign-in")
        .role("button")
        .label("Sign In with Google")
        .default_button()
        .focusable(true)
        .size(188.0, 44.0)
        .radius(7.0)
        .cursor(Cursor::Pointer)
        .pixels(&SIGN_IN)
        .hover(t.hover)
        .press(t.press)
        .on_press(|s: &mut Canvas, tx: &mut Tx| s.google_action(Action::SignIn, tx))
}

// A recent pick may be available before the next Drive listing. Keep it
// accessible after a failed import, without presenting the same file twice.
#[derive(Clone, Copy)]
enum Entry {
    Listed(usize),
    Recent,
}

impl Entry {
    fn key(self) -> String {
        match self {
            Self::Listed(i) => format!("google-file-{i}"),
            Self::Recent => "google-selection".into(),
        }
    }

    fn open(self, s: &mut Canvas, tx: &mut Tx) {
        match self {
            Self::Listed(i) => s.google_open_file(i, tx),
            Self::Recent => s.google_action(Action::Import, tx),
        }
    }
}

fn results(s: &Canvas) -> Vec<Entry> {
    let g = &s.google;
    let q = g.search.text.trim().to_lowercase();
    let matches = |name: &str| q.is_empty() || name.to_lowercase().contains(&q);
    let mut hits = Vec::new();
    if let Some(last) = &g.selected
        && matches(&last.name)
        && !g.files.iter().any(|f| f.id == last.id)
    {
        hits.push(Entry::Recent);
    }
    for (i, file) in g.files.iter().enumerate() {
        if matches(&file.name) {
            hits.push(Entry::Listed(i));
        }
    }
    hits
}

fn search_key(s: &mut Canvas, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(ev.key, Key::Up | Key::Down | Key::Enter) {
        return false;
    }
    let hits = results(s);
    if hits.is_empty() {
        return true;
    }
    let i = s.google.cursor.min(hits.len() - 1);
    if ev.key == Key::Enter {
        hits[i].open(s, tx);
    } else {
        let delta = if ev.key == Key::Up { hits.len() - 1 } else { 1 };
        s.google.cursor = (i + delta) % hits.len();
        tx.scroll_into_view(hits[s.google.cursor].key());
    }
    true
}

fn reset_cursor(s: &mut Canvas, tx: &mut Tx) {
    s.google.cursor = 0;
    tx.scroll_to_instant("google-list", 0.0, 0.0);
}

fn search(s: &Canvas, t: &Theme) -> El {
    let field = text_input(&s.google.search, font(13.0, 400.0))
        .key("google-search")
        .label("Search Spreadsheets")
        .autofocus()
        .placeholder("Search spreadsheets shared with Tables", t.muted)
        .single_line()
        .color(t.text)
        .caret(t.accent, t.accent.alpha(0.25))
        .align_y(Align::Center)
        .no_focus_ring()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .on_edit(|s: &mut Canvas| &mut s.google.search)
        .on_input_change(reset_cursor)
        .on_input_key(search_key);
    let search = row()
        .grow(1.0)
        .min_w(0.0)
        .h(30.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(7.0)
        .fill(t.field)
        .child(icon(&icons::SEARCH, 16.0).color(t.muted))
        .child(field)
        .children((!s.google.search.text.is_empty()).then(|| {
            el().key("google-clear-search")
                .role("button")
                .label("Clear Search")
                .size(18.0, 18.0)
                .center()
                .radius(9.0)
                .hover(t.hover)
                .preserve_focus_on_press(true)
                .child(icon(&icons::CLOSE, 13.0).color(t.muted))
                .on_press(|s: &mut Canvas, tx: &mut Tx| {
                    s.google.search.clear();
                    reset_cursor(s, tx);
                })
        }));
    let refresh = match s.google.error {
        Some(api::SIGN_IN) => None,
        Some(_) => Some(action(t, "google-retry", "Retry", false, Action::Load)),
        None => Some(action(t, "google-refresh", "Refresh", false, Action::Load)),
    };
    row()
        .key("google-search-bar")
        .w_full()
        .gap(8.0)
        .child(search)
        .children(refresh)
}

const ROW_HEIGHT: f32 = 48.0;

fn file_row(s: &Canvas, t: &Theme, entry: Entry, current: bool) -> El {
    let (id, name, editable) = match entry {
        Entry::Listed(i) => {
            let file = &s.google.files[i];
            (&file.id, &file.name, file.editable)
        }
        Entry::Recent => {
            let file = s.google.selected.as_ref().unwrap();
            (&file.id, &file.name, file.editable)
        }
    };
    let (verb, detail, help) = match s.google_existing(id) {
        Ok(Some(i)) => {
            let canvas = &s.projects[i];
            let count = match canvas.tables.len() {
                1 => "1 table".into(),
                n => format!("{n} tables"),
            };
            (
                "Open Canvas",
                format!("{count} · On this Mac"),
                format!("Open {} with your local edits", canvas.name),
            )
        }
        Ok(None) => {
            let access = if editable {
                "Can edit in Google Sheets"
            } else {
                "View only in Google Sheets"
            };
            let help = s
                .google
                .selected
                .as_ref()
                .filter(|f| f.id == *id)
                .map_or_else(
                    || "Import all tabs onto one canvas.".into(),
                    |f| import_summary(f.tabs.len()),
                );
            ("Import", access.into(), help)
        }
        Err(reason) => (
            "Recently Deleted",
            "Recover this canvas from the sidebar".into(),
            reason.into(),
        ),
    };
    let mut item = row()
        .role("button")
        .label(format!("{verb}, {name}, {detail}"))
        .help(format!("{name}\n{help}"))
        .focusable(true)
        .w_full()
        .h(ROW_HEIGHT)
        .px(10.0)
        .gap(10.0)
        .items_center()
        .radius(7.0)
        .hover(t.hover)
        .press(t.press)
        .cursor(Cursor::Pointer)
        .child(icon(&GRID, 20.0).color(t.accent))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(name)
                        .w_full()
                        .truncate()
                        .font(font(13.0, 550.0))
                        .color(t.text),
                )
                .child(
                    text(detail)
                        .w_full()
                        .truncate()
                        .font(font(11.5, 400.0))
                        .color(t.muted),
                ),
        )
        .child(text(verb).font(font(12.0, 550.0)).color(t.accent))
        .on_press(move |s: &mut Canvas, tx: &mut Tx| entry.open(s, tx));
    if current {
        item = item.fill(t.accent.alpha(0.12));
    }
    item
}

fn browser(s: &Canvas, t: &Theme) -> El {
    let hits = Rc::new(results(s));
    let mut list = col()
        .key("google-list")
        .role("list")
        .label("Spreadsheets Shared with Tables")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if hits.is_empty() {
        let message = if s.google.error == Some(api::SIGN_IN) {
            "Sign in again to see your spreadsheets."
        } else if !s.google.search.text.trim().is_empty() {
            "No matching spreadsheets. Try a different name or choose from Drive."
        } else if s.google.error.is_some() {
            "No spreadsheets available"
        } else {
            "Choose a spreadsheet to give Tables access.\nIt will appear here next time."
        };
        list = list.child(
            text(message)
                .key("google-empty")
                .w_full()
                .mt(20.0)
                .align(Align::Center)
                .font(font(13.0, 400.0))
                .color(t.muted),
        );
    } else {
        let keys = hits.clone();
        let theme = *t;
        list = list.child(
            col()
                .key("google-rows")
                .w_full()
                .pr(8.0)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    hits.len(),
                    ROW_HEIGHT,
                    move |_: &Canvas, i| keys[i].key().into(),
                    move |s: &Canvas, i| file_row(s, &theme, hits[i], s.google.cursor == i),
                ),
        );
    }
    list.scroll_bar(&ui::kit(t))
}

pub(in crate::canvas) fn dialog(s: &Canvas, t: &Theme) -> Option<El> {
    let g = &s.google;
    if !g.open {
        return None;
    }
    if let Some(differences) = &g.review {
        return Some(backdrop(review::sheet(s, t, differences)));
    }
    let account = g.account.as_ref();
    let account = account.filter(|_| g.busy.is_none() && !g.updating);
    let mut header = row()
        .key("google-header")
        .w_full()
        .items_center()
        .gap(8.0)
        .child(icon(&icons::CLOUD, 21.0).color(t.accent))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("Google Sheets").font(font(15.0, 600.0)).color(t.text))
                .children(account.map(|email| {
                    text(email)
                        .key("google-account")
                        .font(font(12.0, 400.0))
                        .color(t.muted)
                        .truncate()
                        .help(email)
                })),
        );
    if account.is_some() {
        header = header.child(
            action(
                t,
                "google-disconnect",
                "Disconnect",
                false,
                Action::Disconnect,
            )
            .help("Remove this account from Tables on this Mac."),
        );
    }
    let mut panel = col()
        .key("google-panel")
        .role("dialog")
        .label("Google Sheets")
        .modal_tx(true, Canvas::google_close)
        .w(if account.is_some() { 520.0 } else { 448.0 })
        .padding(18.0)
        .gap(12.0)
        .radius(12.0)
        .fill(t.panel)
        .border(1.0, t.edge)
        .shadow(8.0, 28.0, t.shadow)
        .child(
            header.child(
                ui::icon_button(t, "google-close", "Close", &icons::CLOSE, false)
                    .on_press(Canvas::google_close),
            ),
        );
    if !g.updating {
        panel = panel.focus_return("google-settings");
    }
    let line = |message: &str| {
        text(message)
            .w_full()
            .wrap()
            .font(font(13.0, 400.0))
            .color(t.muted)
    };
    let mut actions = row()
        .key("google-actions")
        .w_full()
        .justify_end()
        .items_center()
        .gap(8.0);
    if let Some(busy) = g.busy {
        let message = match busy {
            Action::Load => "Checking your account and loading spreadsheets…",
            Action::Resume => "Opening your last spreadsheet…",
            Action::Configure => "Setting up Google Sheets…",
            Action::SignIn => "Finish signing in with Google.",
            Action::Pick => "Choose a spreadsheet in Google Picker.",
            Action::Import => "Importing all tabs onto one canvas, one table per tab…",
            Action::Update => "Checking Google Sheets for changes…",
            Action::Send => "Sending your changes to Google Sheets…",
            Action::Disconnect => "Disconnecting your account…",
        };
        panel = panel.child(line(message).key("google-status").role("status"));
        if busy.can_stop() {
            actions = actions
                .child(button(t, "google-cancel", "Cancel", false).on_press(Canvas::google_cancel));
        }
    } else if g.updating {
        let account = button(t, "google-manage", "Google Account…", false);
        let next = match g.error {
            Some(api::SIGN_IN | OTHER_ACCOUNT) => sign_in(t),
            _ => button(t, "google-try-again", "Try Again", true).on_press(Canvas::google_update),
        };
        actions = actions
            .child(account.on_press(Canvas::google_open))
            .child(el().grow(1.0))
            .child(next.autofocus());
    } else if account.is_some() {
        let rows = g.files.len().clamp(2, 7) as f32;
        let extra = if g.error.is_some() { 56.0 } else { 0.0 };
        panel = panel
            .h((178.0 + rows * ROW_HEIGHT + extra).min(s.window.1 - 40.0))
            .child(search(s, t))
            .child(browser(s, t));
        actions = actions.child(
            text("One canvas per spreadsheet, one table per tab.\nEdits stay on this Mac until you send them.")
                .key("google-local-edits")
                .grow(1.0)
                .min_w(0.0)
                .wrap()
                .font(font(12.0, 400.0))
                .color(t.muted),
        );
        if g.error == Some(api::SIGN_IN) {
            actions = actions.child(sign_in(t));
        } else {
            let empty = g.files.is_empty() && g.selected.is_none();
            let label = if empty {
                "Choose from Drive…"
            } else {
                "Choose Another in Drive…"
            };
            actions = actions.child(
                action(t, "google-pick", label, empty, Action::Pick)
                    .help("Choose a spreadsheet outside this list to give Tables access."),
            );
        }
    } else if g.configured {
        panel = panel.child(line("Browse the spreadsheets you’ve shared with Tables. Each spreadsheet opens on one canvas, with one table per tab. Your edits stay on this Mac until you send them."));
        actions = actions
            .child(
                action(
                    t,
                    "google-change-setup",
                    "Change Setup…",
                    false,
                    Action::Configure,
                )
                .help("Choose a different settings file for Google sign-in."),
            )
            .child(el().grow(1.0))
            .child(sign_in(t).autofocus());
    } else {
        panel = panel.child(line("Choose the JSON file for your Google Desktop OAuth client to set up sign-in on this Mac."));
        if g.error.is_some() {
            actions = actions.child(action(t, "google-retry", "Retry", false, Action::Load));
        }
        actions = actions.child(action(
            t,
            "google-configure",
            "Choose Client JSON…",
            true,
            Action::Configure,
        ));
    }
    if let Some(error) = g.error.filter(|_| g.busy.is_none()) {
        panel = panel.child(
            line(error)
                .key("google-error")
                .role("alert")
                .color(t.danger),
        );
    }
    Some(backdrop(panel.child(actions)))
}

fn backdrop(panel: El) -> El {
    el().key("google-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(Color::BLACK.alpha(0.25))
        .child(panel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{build, google::File};
    use rune::Env;

    const FRAME: f64 = 1.0 / 60.0;

    #[test]
    fn one_spreadsheet_always_describes_one_canvas() {
        assert!(import_summary(1).contains("one table on one canvas"));
        assert!(import_summary(22).contains("22 tabs as 22 tables on one canvas"));
    }

    #[test]
    fn sign_in_is_separate_from_picking_a_spreadsheet() {
        let mut rt = build().headless_runtime((740.0, 440.0), Env::new(false, 2.0));
        rt.frame(FRAME);
        rt.state.google.configured = true;
        rt.click("google-settings");
        assert!(rt.find("google-sign-in").is_some());
        assert!(rt.find("google-change-setup").is_some());
        assert!(rt.find("google-configure").is_none());
        assert!(rt.find("google-pick").is_none());
        // Return signs in. A preview can only say why not.
        rt.frame(FRAME);
        rt.key(Key::Enter.into());
        rt.frame(FRAME);
        assert!(rt.state.google.error.take().unwrap().contains("preview"));
        rt.update(|s, _| s.google.account = Some("user@example.com".into()));
        rt.frame(FRAME);
        assert!(rt.find("google-sign-in").is_none());
        assert!(rt.find("google-change-setup").is_none());
        assert!(rt.find("google-empty").is_some());
        assert!(rt.find("google-pick").is_some());
    }

    #[test]
    fn large_list_scrolls_with_keyboard_in_the_smallest_window() {
        let mut rt = build().headless_runtime((740.0, 440.0), Env::new(true, 2.0));
        rt.frame(FRAME);
        rt.state.google.configured = true;
        rt.state.google.account = Some(format!("{}@example.com", "long".repeat(15)));
        rt.state.google.files = (0..1000)
            .map(|i| File {
                id: i.to_string(),
                name: format!("Budget {i}"),
                editable: true,
            })
            .collect();
        rt.click("google-settings");
        assert!(rt.find("google-file-0").is_some());
        assert!(rt.find("google-file-999").is_none());
        rt.key(Key::Up.into());
        rt.settle_all();
        rt.frame(FRAME);
        assert_eq!(rt.state.google.cursor, 999);
        let y = rt.find("google-file-999").unwrap().1;
        assert!(rt.find("google-close").unwrap().1 > 20.0);
        assert!(rt.find("google-search").unwrap().1 < y);
        assert!(y < rt.find("google-pick").unwrap().1);
        assert!(rt.find("google-pick").unwrap().1 < 420.0);
        rt.key(Key::Text("missing".into()).into());
        rt.frame(FRAME);
        assert!(rt.find("google-empty").is_some());
        rt.click("google-clear-search");
        assert_eq!(rt.state.google.cursor, 0);
        assert!(rt.find("google-file-0").is_some());
        rt.update(|s, _| s.google.error = Some(api::SIGN_IN));
        rt.frame(FRAME);
        assert!(rt.find("google-sign-in").unwrap().1 < 420.0);
    }
}
