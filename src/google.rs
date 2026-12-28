//! A session link to one Google tab. Only typed cell inputs cross the worker boundary.

mod live;
#[cfg(test)]
mod roundtrip;
mod write;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
#[cfg(not(test))]
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
#[cfg(not(test))]
use std::time::{Duration, Instant};

use rune::{Align, El, Key, TextEdit, Tx, col, row, text, text_input};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::app::App;
use crate::engine::refs::{MAX_COLS, MAX_ROWS};
use crate::engine::{Cell, Format, Pos, Sheet, Value, value};
use crate::theme::{Theme, font, icons};
use crate::ui::{button, icon_button};

const SIGN_IN: &str = "Set up Google Cloud CLI access to Sheets as described in the README.";
const INVALID: &str = "Google returned incomplete or unsupported sheet data.";

#[derive(Clone, Debug, PartialEq)]
struct Tab {
    book: String,
    gid: u32,
}

impl Tab {
    fn parse(url: &str) -> Result<Self, String> {
        let url = url.trim();
        let book = url
            .strip_prefix("https://docs.google.com/spreadsheets/d/")
            .and_then(|s| s.split_once('/'))
            .map(|(book, _)| book)
            .filter(|id| {
                (1..=256).contains(&id.len())
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
            .ok_or("Paste the address of a tab from docs.google.com/spreadsheets.")?;
        let gid = url
            .rsplit(['?', '#', '&'])
            .find_map(|field| field.strip_prefix("gid="))
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|n| *n <= i32::MAX as u32)
            .ok_or("Copy the tab’s address from your browser, including gid=…")?;
        Ok(Self {
            book: book.into(),
            gid,
        })
    }

    // Unlike getByDataFilter, spreadsheets.get accepts a read-only sign-in. Resolve
    // the gid first, then verify it again in case the tab changed between the GETs.
    fn read_with(
        &self,
        mut get: impl FnMut(&str, Option<&str>) -> Result<Json, String>,
    ) -> Result<Remote, String> {
        let url = format!(
            "https://sheets.googleapis.com/v4/spreadsheets/{}",
            self.book
        );
        let metadata = get(
            &format!("{url}?fields=spreadsheetId,sheets(properties(sheetId,title))"),
            None,
        )?;
        if metadata["spreadsheetId"].as_str() != Some(&self.book) {
            return Err(INVALID.into());
        }
        let title = metadata["sheets"]
            .as_array()
            .ok_or(INVALID)?
            .iter()
            .find(|s| s["properties"]["sheetId"].as_u64() == Some(self.gid.into()))
            .and_then(|s| s["properties"]["title"].as_str())
            .ok_or("Couldn’t find this tab. Copy its address again.")?;
        let range = format!("'{}'", title.replace('\'', "''"));
        let fields = "spreadsheetId,sheets(properties(sheetId,title),data(startRow,startColumn,rowData(values(userEnteredValue,effectiveFormat(numberFormat(type))))))";
        self.decode(get(&format!("{url}?fields={fields}"), Some(&range))?)
    }

    fn decode(&self, reply: Json) -> Result<Remote, String> {
        if reply["spreadsheetId"].as_str() != Some(&self.book) {
            return Err(INVALID.into());
        }
        let [tab] = reply["sheets"].as_array().ok_or(INVALID)?.as_slice() else {
            return Err("Couldn’t find this tab. Copy its address again.".into());
        };
        if tab["properties"]["sheetId"].as_u64() != Some(self.gid.into()) {
            return Err("Google returned a different tab.".into());
        }
        let title = tab["properties"]["title"].as_str().ok_or(INVALID)?;
        let [grid] = tab["data"].as_array().ok_or(INVALID)?.as_slice() else {
            return Err(INVALID.into());
        };
        let grid: Grid = serde_json::from_value(grid.clone()).map_err(|_| INVALID)?;
        if grid.start_column >= MAX_COLS as usize || grid.start_row >= MAX_ROWS as usize {
            return Err(INVALID.into());
        }
        let mut cells = BTreeMap::new();
        let mut formats = BTreeMap::new();
        for (r, row) in grid.row_data.into_iter().enumerate() {
            for (c, cell) in row.values.into_iter().enumerate() {
                let Some(input) = cell.user_entered_value else {
                    continue;
                };
                if matches!(&input, Input::Formula(f) if crate::engine::functions::local_duration(f))
                {
                    return Err("This tab has incompatible duration formulas. Open it in Google Sheets instead.".into());
                }
                let col = grid.start_column + c;
                let row = grid.start_row + r;
                if col >= MAX_COLS as usize || row >= MAX_ROWS as usize || cells.len() >= 50_000 {
                    return Err(
                        "This tab is too large. Use at most 50,000 entries within A1:ZZ100000."
                            .into(),
                    );
                }
                let pos = Pos::new(col as u32, row as u32);
                if matches!(input, Input::Number(_) | Input::Formula(_)) {
                    let hint = match cell.effective_format["numberFormat"]["type"].as_str() {
                        Some("DATE" | "DATE_TIME") => Some(Format::Date),
                        Some("PERCENT") => Some(Format::Percent),
                        _ => None,
                    };
                    if let Some(format) = hint {
                        formats.insert(pos, format);
                    }
                }
                cells.insert(pos, input);
            }
        }
        Ok(Remote {
            title: title.into(),
            cells,
            formats,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Grid {
    #[serde(default)]
    start_row: usize,
    #[serde(default)]
    start_column: usize,
    #[serde(default)]
    row_data: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    #[serde(default)]
    values: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    user_entered_value: Option<Input>,
    #[serde(default)]
    effective_format: Json,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
enum Input {
    #[serde(rename = "stringValue")]
    Text(String),
    #[serde(rename = "numberValue")]
    Number(f64),
    #[serde(rename = "boolValue")]
    Bool(bool),
    #[serde(rename = "formulaValue")]
    Formula(String),
}

impl Input {
    fn local(cell: &Cell) -> Option<Self> {
        if cell.input.is_empty() {
            return None;
        }
        if cell.style.format == Format::Text {
            return Some(Self::Text(cell.input.to_string()));
        }
        if cell.is_formula() {
            return Some(Self::Formula(cell.input.to_string()));
        }
        Some(match value::parse_literal(&cell.input).0 {
            Value::Num(n) => Self::Number(n),
            Value::Bool(b) => Self::Bool(b),
            Value::Text(t) => Self::Text(t.to_string()),
            _ => Self::Text(cell.input.to_string()),
        })
    }

    fn cell(&self) -> Cell {
        let input = match self {
            Self::Text(s) => value::literal_text(s),
            Self::Formula(s) => s.clone(),
            Self::Number(n) => n.to_string(),
            Self::Bool(b) => b.to_string().to_uppercase(),
        };
        Cell {
            input: input.into(),
            ..Cell::default()
        }
    }
}

struct Remote {
    title: String,
    cells: BTreeMap<Pos, Input>,
    formats: BTreeMap<Pos, Format>,
}

impl Remote {
    fn sheet(&self) -> Sheet {
        let mut sheet = Sheet::default();
        for (&p, input) in &self.cells {
            let mut cell = input.cell();
            if let Some(&format) = self.formats.get(&p) {
                cell.style.format = format;
            }
            sheet.put(p, cell);
        }
        sheet
    }
}

// Use the user's existing ADC setup. Never put the token on the command line or in a table.
#[cfg(not(test))]
fn access_token() -> Result<String, String> {
    let path = ["/opt/homebrew/bin/gcloud", "/usr/local/bin/gcloud"]
        .into_iter()
        .find(|path| Path::new(path).is_file())
        .ok_or(SIGN_IN)?;
    let mut child = Command::new(path)
        .args([
            "auth",
            "application-default",
            "print-access-token",
            "--quiet",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| SIGN_IN)?;
    let start = Instant::now();
    while child.try_wait().map_err(|_| SIGN_IN)?.is_none() {
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Google sign-in timed out. Check your connection and try again.".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().map_err(|_| SIGN_IN)?;
    let token = std::str::from_utf8(&out.stdout)
        .map_err(|_| SIGN_IN)?
        .trim();
    if !out.status.success()
        || token.is_empty()
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
    {
        return Err(SIGN_IN.into());
    }
    Ok(token.into())
}

enum Method<'a> {
    Get(Option<&'a str>),
    Post(&'a str),
}

fn curl() -> Command {
    let mut cmd = Command::new("/usr/bin/curl");
    cmd.args([
        "-q",
        "--silent",
        "--max-time",
        "25",
        "--max-filesize",
        "8388608",
        "--write-out",
        "\n%{http_code}",
        "--config",
        "-",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(test)]
    cmd.args(["--noproxy", "127.0.0.1"]);
    cmd
}

fn request(token: &str, url: &str, method: Method<'_>) -> Result<Json, String> {
    let mut child = curl()
        .spawn()
        .map_err(|_| "Couldn’t start the Google Sheets request.")?;
    // The spreadsheet ID is also private. Keep all per-request data off the process list.
    let url = Json::String(url.to_string());
    let mut config = format!("url = {url}\nheader = \"Authorization: Bearer {token}\"\n");
    match method {
        Method::Get(None) => {}
        Method::Get(Some(range)) => {
            let query = Json::String(format!("ranges={range}"));
            config.push_str(&format!("url-query = {query}\n"));
        }
        Method::Post(body) => {
            let data = Json::String(body.to_string());
            config.push_str(&format!(
                "header = \"Content-Type: application/json\"\ndata-binary = {data}\n"
            ));
        }
    }
    let sent = child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(config.as_bytes());
    let out = child
        .wait_with_output()
        .map_err(|_| "Couldn’t reach Google Sheets.")?;
    if out.status.code() == Some(63) {
        return Err("This tab exceeds the 8 MB response limit.".into());
    }
    if !out.status.success() || sent.is_err() {
        return Err("Couldn’t reach Google Sheets. Check your connection.".into());
    }
    let raw = std::str::from_utf8(&out.stdout).map_err(|_| INVALID)?;
    let (body, status) = raw.rsplit_once('\n').ok_or(INVALID)?;
    match status {
        "200" => serde_json::from_str(body).map_err(|_| INVALID.into()),
        "401" => Err(SIGN_IN.into()),
        "403" => Err("Check your access to the tab and that the Sheets API is enabled.".into()),
        "404" => {
            Err("Couldn’t find the spreadsheet. Check its address and sharing settings.".into())
        }
        "429" => Err("Google is rate limiting requests. Try again later.".into()),
        _ => Err(format!(
            "Google Sheets couldn’t complete the request (HTTP {status})."
        )),
    }
}

pub struct Google {
    visible: bool,
    address: TextEdit,
    error: Option<String>,
    pending: Option<(Tab, Reply)>,
    #[cfg(test)]
    fixture: Option<std::net::SocketAddr>,
}

type Reply = Receiver<Result<Remote, String>>;
type Request<'a> = dyn Fn(&str, Method<'_>) -> Result<Json, String> + 'a;

/// Session-only, never copied into a duplicated or synchronized document.
pub struct Link {
    tab: Tab,
    title: String,
    base: BTreeMap<Pos, Input>,
    pending: Option<Reply>,
    preview: Option<(Sheet, Remote)>,
    conflict: Option<Remote>,
    outgoing: Option<write::Preview>,
    writing: bool,
    notice: Option<&'static str>,
    live: live::Mode,
    error: Option<String>,
}

impl Link {
    pub fn url(&self) -> String {
        format!(
            "https://docs.google.com/spreadsheets/d/{}/edit#gid={}",
            self.tab.book, self.tab.gid
        )
    }
}

fn inputs(sheet: &Sheet) -> BTreeMap<Pos, Input> {
    sheet
        .cells()
        .iter()
        .filter_map(|(&p, cell)| Some((p, Input::local(cell)?)))
        .collect()
}

impl Google {
    fn worker(
        &self,
        tx: &mut Tx,
        job: impl FnOnce(&Request<'_>) -> Result<Remote, String> + Send + 'static,
    ) -> Reply {
        let (send, recv) = channel();
        #[cfg(test)]
        let fixture = self.fixture;
        std::thread::spawn(move || {
            #[cfg(not(test))]
            let result =
                access_token().and_then(|token| job(&|url, method| request(&token, url, method)));
            #[cfg(test)]
            let result = roundtrip::local_only(fixture, job);
            // Cancel or unlink drops the receiver.
            let _ = send.send(result);
        });
        tx.wake_at(tx.clock() + 0.1);
        recv
    }

    fn fetch(&self, tab: Tab, tx: &mut Tx) -> Reply {
        self.worker(tx, move |send| {
            tab.read_with(|url, range| send(url, Method::Get(range)))
        })
    }

    fn close(&mut self) {
        self.visible = false;
        self.address.clear();
        self.pending = None;
        self.error = None;
    }
}

fn receive(recv: &Reply, clock: f64, tx: &mut Tx) -> Option<Result<Remote, String>> {
    match recv.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Empty) => {
            tx.wake_at(clock + 0.1);
            None
        }
        Err(TryRecvError::Disconnected) => Some(Err("Google Sheets request stopped.".into())),
    }
}

impl Default for Google {
    fn default() -> Self {
        Self {
            visible: false,
            address: TextEdit::new(""),
            error: None,
            pending: None,
            #[cfg(test)]
            fixture: None,
        }
    }
}

impl App {
    pub fn show_google(&mut self, tx: &mut Tx) {
        self.google.visible = true;
        tx.focus("google-url", false);
    }

    fn open_google(&mut self, tx: &mut Tx) {
        if self.google.pending.is_some() {
            return;
        }
        let tab = match Tab::parse(&self.google.address.text) {
            Ok(tab) => tab,
            Err(e) => {
                self.google.error = Some(e);
                return;
            }
        };
        tx.blur();
        self.google.error = None;
        self.google.pending = Some((tab.clone(), self.google.fetch(tab, tx)));
    }

    fn refresh_google(&mut self, tx: &mut Tx) {
        self.settle(tx);
        if let Some(link) = &mut self.docs[self.open].google
            && link.pending.is_none()
        {
            link.preview = None;
            link.notice = None;
            link.error = None;
            link.pending = Some(self.google.fetch(link.tab.clone(), tx));
        }
    }

    fn confirm_refresh(&mut self, tx: &mut Tx) {
        let Some(mut link) = self.doc_mut().google.take() else {
            return;
        };
        if let Some((before, remote)) = link.preview.take() {
            link.error = if self.sheet() != &before {
                Some("Your table changed. Refresh again.".into())
            } else {
                self.apply_google(&mut link, remote, true, tx).err()
            };
        }
        self.doc_mut().google = Some(link);
    }

    fn keep_google_copy(&mut self, tx: &mut Tx) {
        let Some(link) = &mut self.doc_mut().google else {
            return;
        };
        let Some(remote) = link.conflict.take() else {
            return;
        };
        link.error = None;
        link.notice = Some("Google copy saved separately");
        self.new_doc(
            &format!("{} (Google copy)", remote.title),
            remote.sheet(),
            tx,
        );
    }

    fn apply_google(
        &mut self,
        link: &mut Link,
        remote: Remote,
        confirmed: bool,
        tx: &mut Tx,
    ) -> Result<(), String> {
        if self.editing.is_some() {
            return Err("Finish your cell edit, then refresh again.".into());
        }
        let mut updates = Vec::new();
        let positions: BTreeSet<_> = link
            .base
            .keys()
            .chain(remote.cells.keys())
            .copied()
            .collect();
        for p in positions {
            let (old, new) = (link.base.get(&p), remote.cells.get(&p));
            if old == new {
                continue;
            }
            let local = self.sheet().cell(p).and_then(Input::local);
            if local.as_ref() == new {
                continue;
            }
            if local.as_ref() != old {
                link.conflict = Some(remote);
                return Err(format!("Both copies changed {p}. Nothing was replaced."));
            }
            let mut cell = new.map(Input::cell).unwrap_or_default();
            cell.style = self.sheet().style(p);
            if cell.style.format == Format::Text && new.is_some() {
                if let Some(Input::Text(s)) = new {
                    cell.input = s.as_str().into();
                } else {
                    cell.style.format = Format::Auto;
                }
            }
            if cell.style.format == Format::Auto
                && let Some(&format) = remote.formats.get(&p)
            {
                cell.style.format = format;
            }
            updates.push((p, cell));
        }
        // An edit may have reordered records. Sheets identifies cells by address, not row identity.
        if !confirmed && !updates.is_empty() && inputs(self.sheet()) != link.base {
            link.preview = Some((self.sheet().clone(), remote));
            return Ok(());
        }
        self.change(tx, |sheet| {
            for (p, cell) in updates {
                sheet.put(p, cell);
            }
        });
        link.base = remote.cells;
        link.title = remote.title;
        link.notice = Some(if inputs(self.sheet()) == link.base {
            "Refreshed from Google"
        } else {
            "Unsent changes"
        });
        Ok(())
    }

    pub fn poll_google(&mut self, clock: f64, tx: &mut Tx) -> bool {
        // A background response waits on its own document until that document is visible.
        let mut changed = false;
        if let Some(link) = &self.doc().google
            && !(link.live.active() && self.editing.is_some() && !link.writing)
            && let Some(recv) = &link.pending
            && let Some(result) = receive(recv, clock, tx)
        {
            let mut link = self.doc_mut().google.take().unwrap();
            link.pending = None;
            if link.writing {
                link.writing = false;
                match result {
                    Ok(remote) => {
                        link.base = remote.cells;
                        link.title = remote.title;
                        link.notice = Some(if inputs(self.sheet()) == link.base {
                            "Sent to Google"
                        } else {
                            "Unsent changes"
                        });
                    }
                    Err(e) => link.error = Some(e),
                }
            } else {
                link.error = result
                    .and_then(|remote| self.apply_google(&mut link, remote, false, tx))
                    .err();
            }
            if link.error.is_some() || link.preview.is_some() {
                link.live = live::Mode::Off;
            }
            self.doc_mut().google = Some(link);
            changed = true;
        }
        changed |= self.poll_live(clock, tx);
        let Some((_, recv)) = &self.google.pending else {
            return changed;
        };
        let Some(result) = receive(recv, clock, tx) else {
            return changed;
        };
        let (tab, _) = self.google.pending.take().unwrap();
        match result {
            Ok(remote) => {
                self.google.close();
                self.new_doc(&remote.title, remote.sheet(), tx);
                self.doc_mut().google = Some(Link {
                    tab,
                    title: remote.title,
                    base: remote.cells,
                    pending: None,
                    preview: None,
                    conflict: None,
                    outgoing: None,
                    writing: false,
                    notice: None,
                    live: live::Mode::Off,
                    error: None,
                });
            }
            Err(e) => self.google.error = Some(e),
        }
        true
    }
}

pub fn bar(app: &App, t: &Theme) -> Option<El> {
    let g = &app.google;
    if !g.visible {
        let link = app.doc().google.as_ref()?;
        if let Some(panel) = live::panel(link, t) {
            return Some(panel);
        }
        if let Some(preview) = &link.outgoing {
            return Some(write::confirmation(t, link, preview));
        }
        if link.conflict.is_some()
            && let Some(message) = &link.error
        {
            let keep = button(t, "google-keep-copy", "Keep Google Copy")
                .px(10.0)
                .fill(t.accent)
                .child(
                    text("Keep Google Copy")
                        .font(font(12.0, 600.0))
                        .color(t.on_accent),
                )
                .on_press(App::keep_google_copy);
            let dismiss = button(t, "google-dismiss", "Dismiss")
                .preserve_focus_on_press(true)
                .child(text("Dismiss").font(font(12.0, 500.0)).color(t.text))
                .on_press(|s: &mut App| {
                    if let Some(link) = &mut s.doc_mut().google {
                        link.conflict = None;
                        link.error = None;
                        link.notice = Some("Refresh conflict dismissed");
                    }
                });
            return Some(
                col()
                    .w_full()
                    .padding(10.0)
                    .gap(6.0)
                    .fill(t.sidebar)
                    .child(
                        text(message.clone())
                            .role("alert")
                            .label(message.clone())
                            .font(font(12.0, 500.0))
                            .color(t.danger)
                            .wrap(),
                    )
                    .child(row().gap(12.0).child(keep).child(dismiss)),
            );
        }
        if link.preview.is_some() {
            return Some(col().w_full().px(12.0).py(6.0).fill(t.sidebar)
                .child(text("Both copies changed. Match by cell address only if rows and columns still line up.")
                    .font(font(12.0,500.0)).wrap().color(t.text))
                .child(row().gap(12.0)
                    .child(button(t,"google-apply","Apply by Cell Address").preserve_focus_on_press(true)
                        .child(text("Apply by Cell Address").font(font(12.0,600.0)).color(t.ink(crate::engine::Tint::Green)))
                        .on_press(App::confirm_refresh))
                    .child(button(t,"google-discard","Cancel Refresh").preserve_focus_on_press(true)
                        .child(text("Cancel").font(font(12.0,500.0)).color(t.text))
                        .on_press(|s:&mut App| {
                            if let Some(link)=&mut s.doc_mut().google {link.preview=None;}
                        }))));
        }
        let message = if link.writing {
            "Sending changes to Google…"
        } else if link.pending.is_some() {
            "Refreshing Google Sheet…"
        } else {
            link.error
                .as_deref()
                .or(link.notice)
                .unwrap_or("Google Sheets")
        };
        let message = format!("{message} · {}", link.title);
        return Some(
            row()
                .w_full()
                .px(12.0)
                .h(36.0)
                .gap(8.0)
                .items_center()
                .fill(t.sidebar)
                .child(
                    text(message.clone())
                        .key("google-status")
                        .role("status")
                        .label(message.to_string())
                        .help(message.to_string())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .font(font(12.0, 500.0))
                        .color(if link.error.is_some() {
                            t.danger
                        } else {
                            t.muted
                        }),
                )
                .children(link.pending.is_none().then(|| {
                    button(t, "google-live", "Set Up Live Sync")
                        .px(8.0)
                        .child(text("Live Sync…").font(font(12.0, 600.0)).color(t.text))
                        .on_press(App::offer_live)
                }))
                .children(link.pending.is_none().then(|| {
                    button(t, "google-refresh", "Refresh Google Sheet")
                        .px(8.0)
                        .child(
                            text("Refresh")
                                .font(font(12.0, 600.0))
                                .color(t.ink(crate::engine::Tint::Green)),
                        )
                        .on_press(App::refresh_google)
                }))
                .children(link.pending.is_none().then(|| {
                    button(t, "google-review", "Review Changes for Google Sheets")
                        .px(8.0)
                        .child(text("Send Changes…").font(font(12.0, 600.0)).color(t.text))
                        .on_press(App::review_send)
                }))
                .children((!link.writing).then(|| {
                    button(t, "google-unlink", "Unlink Google Sheet")
                        .preserve_focus_on_press(true)
                        .px(8.0)
                        .child(text("Unlink").font(font(12.0, 500.0)).color(t.text))
                        .on_press(|s: &mut App| s.doc_mut().google = None)
                })),
        );
    }
    let cancel = |s: &mut App, tx: &mut Tx| {
        s.google.close();
        tx.blur();
    };
    let mut controls = row().w_full().items_center().gap(8.0);
    if g.pending.is_some() {
        controls = controls.child(
            text("Opening Google Sheet…")
                .font(font(13.0, 500.0))
                .color(t.text)
                .grow(1.0),
        );
    } else {
        controls = controls
            .child(
                text_input(&g.address, font(13.0, 400.0))
                    .key("google-url")
                    .label("Google Sheets tab URL")
                    .placeholder("Paste a Google Sheets tab URL", t.muted)
                    .single_line()
                    .h(28.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .px(9.0)
                    .radius(7.0)
                    .fill(t.bg)
                    .color(t.text)
                    .align_y(Align::Center)
                    .on_edit(|s: &mut App| &mut s.google.address)
                    .on_input_key(move |s: &mut App, ev, tx| {
                        if ev.key == Key::Escape {
                            cancel(s, tx);
                            return true;
                        }
                        false
                    })
                    .on_submit(App::open_google),
            )
            .child(
                button(t, "google-open", "Open Google Sheet")
                    .px(12.0)
                    .fill(t.accent)
                    .child(text("Open").font(font(13.0, 600.0)).color(t.on_accent))
                    .on_press(App::open_google),
            );
    }
    let info = g
        .error
        .as_deref()
        .unwrap_or("Copies one tab to your Tables storage using your Google Cloud CLI sign-in.");
    Some(
        col()
            .w_full()
            .padding(10.0)
            .gap(5.0)
            .fill(t.sidebar)
            .child(controls.child(
                icon_button(t, "google-cancel", "Cancel", &icons::CLOSE, false).on_press(cancel),
            ))
            .child(
                text(info)
                    .key("google-info")
                    .role("status")
                    .label(info.to_string())
                    .font(font(12.0, 400.0))
                    .color(if g.error.is_some() { t.danger } else { t.muted })
                    .wrap(),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn durations_classic_import_refuses_google_financial_formulas() {
        let tab = Tab::parse("https://docs.google.com/spreadsheets/d/book_1/edit#gid=42").unwrap();
        for (formula, financial) in [
            ("=DURATION(A2,B2,5%,5%,1)", true),
            ("=IF(A2=\"\",0,DURATION(A2,B2,5%,5%,1))", true),
            ("=IF(TRUE,\"DURATION(0,1)\",0)", false),
        ] {
            let reply = json!({"spreadsheetId":"book_1","sheets":[{
                "properties":{"sheetId":42,"title":"Bonds"},
                "data":[{"startRow":1,"rowData":[{"values":[
                    {"userEnteredValue":{"numberValue":46027}},
                    {"userEnteredValue":{"numberValue":46392}},
                    {"userEnteredValue":{"formulaValue":formula}}
                ]}]}]
            }]});
            let result = tab.decode(reply);
            if financial {
                assert!(result.err().is_some_and(|s| s.contains("duration")));
            } else {
                assert!(result.is_ok());
            }
        }
    }

    #[test]
    fn durations_classic_reopens_legacy_bond_formulas_without_reinterpreting_them() {
        let at = Pos::new(2, 1);
        let formula = "=DURATION(A2,B2,5%,5%,1)";
        let mut sheet = Sheet::default();
        sheet.enter(Pos::new(0, 1), "1/5/2026");
        sheet.enter(Pos::new(1, 1), "1/5/2027");
        sheet.enter(at, formula);
        sheet.enter(Pos::new(3, 1), "=FORMULATEXT(C2)");
        let doc = crate::store::Doc::new("bonds".into(), "Bonds".into(), 1, sheet);
        let mut prefs = rune::prefs::Prefs::memory();
        assert!(crate::store::save(&mut prefs, &doc));
        assert!(crate::store::save_ids(&mut prefs, &[doc]));
        let app = App::with(prefs);
        assert_eq!(app.sheet().input(at), formula);
        assert_eq!(app.calc.value(at), Value::Err(value::ErrorKind::Name));
        assert_eq!(app.calc.value(Pos::new(3, 1)), Value::text(formula));
    }

    #[test]
    fn google_source_actions_use_the_validated_tab_only() {
        let mut rt = crate::build(|| App::with(rune::prefs::Prefs::memory()))
            .headless_runtime((900.0, 600.0), rune::Env::new(false, 2.0));
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        let source = "https://docs.google.com/spreadsheets/d/book_1/edit?usp=sharing#gid=19";
        let tab = Tab::parse(source).unwrap();
        let (send, recv) = channel();
        rt.state.google.pending = Some((tab, recv));
        send.send(Ok(Remote {
            title: "Sales".into(),
            cells: BTreeMap::new(),
            formats: BTreeMap::new(),
        }))
        .unwrap();
        rt.frame(0.1);
        let expected = "https://docs.google.com/spreadsheets/d/book_1/edit#gid=19";
        rt.update(|s, tx| assert!(s.command("copy-google-link", tx)));
        rt.frame(0.1);
        assert_eq!(clipboard.text().unwrap().as_str(), expected);
        assert!(rt.take_url_requests().is_empty());
        rt.update(|s, tx| assert!(s.command("open-google-link", tx)));
        rt.frame(0.1);
        assert_eq!(rt.take_url_requests(), [expected]);
        rt.click("google-unlink");
        rt.frame(0.1);
        rt.update(|s, tx| assert!(!s.command("open-google-link", tx)));
        assert!(rt.take_url_requests().is_empty());
    }

    #[test]
    fn google_tab_identity_and_typed_entries() {
        let tab =
            Tab::parse("https://docs.google.com/spreadsheets/d/book_1/edit?gid=0#gid=42").unwrap();
        assert_eq!(tab.gid, 42);
        assert!(Tab::parse("https://example.org/spreadsheets/d/book_1/edit#gid=42").is_err());
        assert!(Tab::parse("https://docs.google.com/spreadsheets/d/book_1/edit").is_err());
        let mut reply = json!({"spreadsheetId":"book_1","sheets":[{
            "properties":{"sheetId":42,"title":"Fruit"},
            "data":[{"startRow":1,"rowData":[{"values":[
                {"userEnteredValue":{"stringValue":"=2+2"}},
                {"userEnteredValue":{"numberValue":3}},
                {"userEnteredValue":{"formulaValue":"=B2*2"}},
                {"userEnteredValue":{"boolValue":true}},
                {"userEnteredValue":{"numberValue":25569},"effectiveFormat":{"numberFormat":{"type":"DATE"}}},
                {"userEnteredValue":{"numberValue":0.25},"effectiveFormat":{"numberFormat":{"type":"PERCENT"}}}
            ]}]}]
        }]});
        let mut rt = crate::build(|| App::with(rune::prefs::Prefs::memory()))
            .headless_runtime((900.0, 600.0), rune::Env::new(false, 2.0));
        let before = rt.state.docs.len();
        let (send, recv) = channel();
        rt.state.google.pending = Some((tab.clone(), recv));
        let mut calls = 0;
        let imported = tab.read_with(|url, range| {
            assert!(
                url.starts_with("https://sheets.googleapis.com/v4/spreadsheets/book_1?fields=")
            );
            calls += 1;
            if calls == 1 {
                assert!(range.is_none());
                Ok(json!({"spreadsheetId":"book_1","sheets":[
                    {"properties":{"sheetId":0,"title":"Other"}},
                    {"properties":{"sheetId":42,"title":"Amy's A&B"}}
                ]}))
            } else {
                assert_eq!(range, Some("'Amy''s A&B'"));
                assert!(url.contains("effectiveFormat(numberFormat(type))"));
                Ok(reply.clone())
            }
        });
        assert_eq!(calls, 2);
        send.send(imported).unwrap();
        rt.frame(0.1);
        assert_eq!(rt.state.docs.len(), before + 1);
        assert_eq!(rt.state.doc().title, "Fruit");
        assert_eq!(rt.state.calc.value(Pos::new(0, 1)), Value::text("=2+2"));
        assert_eq!(rt.state.calc.value(Pos::new(2, 1)), Value::Num(6.0));
        assert_eq!(rt.state.calc.value(Pos::new(3, 1)), Value::Bool(true));
        let s = &rt.state;
        assert_eq!(s.calc.display(s.sheet(), Pos::new(4, 1)), "Jan 1, 1970");
        assert_eq!(s.calc.display(s.sheet(), Pos::new(5, 1)), "25%");
        assert!(inputs(s.sheet()) == s.doc().google.as_ref().unwrap().base);
        reply["sheets"][0]["data"][0]["startRow"] = json!(MAX_ROWS);
        assert!(tab.decode(reply.clone()).is_err());
        reply["sheets"][0]["data"][0]["startRow"] = json!(0);
        reply["sheets"][0]["properties"]["sheetId"] = json!(1);
        assert!(tab.decode(reply.clone()).is_err());
        reply["sheets"][0]["properties"]["sheetId"] = json!(42);
        reply["sheets"][0]["data"][0]["rowData"][0]["values"][0]["userEnteredValue"] =
            json!({"numberValue":"not a number"});
        assert!(tab.decode(reply).is_err());
    }

    #[test]
    fn google_refresh_merges_inputs_or_stops_before_any_conflicting_change() {
        let mut rt = crate::build(|| App::with(rune::prefs::Prefs::memory()))
            .headless_runtime((900.0, 600.0), rune::Env::new(false, 2.0));
        let (a, b, c) = (Pos::new(0, 0), Pos::new(1, 0), Pos::new(2, 0));
        let remote = |n| Remote {
            formats: BTreeMap::new(),
            title: "Sheet".into(),
            cells: BTreeMap::from([(a, Input::Number(n)), (b, Input::Number(8.0))]),
        };
        let (send, recv) = channel();
        rt.state.google.pending = Some((
            Tab {
                book: "test".into(),
                gid: 0,
            },
            recv,
        ));
        send.send(Ok(remote(5.0))).unwrap();
        rt.frame(0.1);
        rt.update(|s, tx| {
            s.change(tx, |sheet| {
                sheet.enter(b, "9");
                sheet.restyle(crate::engine::Rect::cell(a), |style| style.bold = true);
            })
        });
        let refresh = |s: &mut App, r: Remote| {
            let (send, recv) = channel();
            s.doc_mut().google.as_mut().unwrap().pending = Some(recv);
            send.send(Ok(r)).unwrap();
        };
        let mut incoming = remote(6.0);
        incoming.cells.insert(c, Input::Formula("=A1+B1".into()));
        incoming.formats.insert(c, Format::Percent);
        refresh(&mut rt.state, incoming);
        rt.frame(0.1);
        assert_eq!(rt.state.sheet().input(a), "5");
        assert_eq!(rt.state.sheet().input(c), "");
        rt.click("google-apply");
        rt.frame(0.1);
        assert_eq!(rt.state.calc.value(c), Value::Num(15.0));
        assert_eq!(rt.state.calc.display(rt.state.sheet(), c), "1500%");
        assert!(rt.state.sheet().style(a).bold);
        let mut conflict = remote(7.0);
        conflict.cells.remove(&b);
        refresh(&mut rt.state, conflict);
        rt.frame(0.1);
        assert_eq!(rt.state.sheet().input(a), "6");
        assert!(
            rt.state
                .doc()
                .google
                .as_ref()
                .unwrap()
                .error
                .as_ref()
                .unwrap()
                .contains("B1")
        );
        let original = rt.state.doc().id.clone();
        let history = rt.state.doc().undo.len();
        rt.click("google-keep-copy");
        rt.frame(0.1);
        assert_eq!(rt.state.doc().title, "Sheet (Google copy)");
        assert!(rt.state.doc().google.is_none());
        assert_eq!(rt.state.sheet().input(a), "7");
        assert_eq!(rt.state.sheet().input(b), "");
        rt.update(|s, tx| s.select_doc(&original, tx));
        assert_eq!(rt.state.doc().undo.len(), history);
        assert_eq!(rt.state.sheet().input(b), "9");
        assert!(rt.state.doc().google.as_ref().unwrap().base.get(&a) == Some(&Input::Number(6.0)));
        let count = rt.state.docs.len();
        let mut incoming = remote(8.0);
        incoming.cells.insert(b, Input::Bool(true));
        refresh(&mut rt.state, incoming);
        rt.frame(0.1);
        rt.click("google-dismiss");
        rt.frame(0.1);
        assert_eq!(rt.state.docs.len(), count);
        assert!(rt.state.doc().google.as_ref().unwrap().conflict.is_none());
        rt.update(|s, tx| s.undo(tx, false));
        assert_eq!(rt.state.sheet().input(a), "5");
        assert_eq!(rt.state.sheet().input(c), "");
        assert_eq!(rt.state.sheet().input(b), "9");
        let d = Pos::new(3, 0);
        let mut next = remote(6.0);
        next.cells.insert(d, Input::Bool(true));
        refresh(&mut rt.state, next);
        rt.frame(0.1);
        assert!(rt.find("google-apply").is_some());
        rt.update(|s, tx| s.change(tx, |sheet| sheet.enter(c, "newer")));
        rt.click("google-apply");
        rt.frame(0.1);
        assert_eq!(rt.state.sheet().input(a), "5");
        assert_eq!(rt.state.sheet().input(c), "newer");
        assert_eq!(rt.state.sheet().input(d), "");
        rt.click("google-unlink");
        rt.frame(0.1);
        assert!(rt.state.doc().google.is_none());
    }
}
