//! An explicit Google Sheets import. Only typed cell inputs cross the worker boundary.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use rune::{Align, El, Key, TextEdit, Tx, col, row, text, text_input};
use serde::Deserialize;
use serde_json::Value as Json;

use crate::app::App;
use crate::engine::refs::{MAX_COLS, MAX_ROWS};
use crate::engine::{Cell, Pos, Sheet, Value, value};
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

    fn fetch(&self) -> Result<Remote, String> {
        let token = access_token()?;
        self.read_with(|url, range| request(&token, url, range))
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
        let fields = "spreadsheetId,sheets(properties(sheetId,title),data(startRow,startColumn,rowData(values(userEnteredValue))))";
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
        for (r, row) in grid.row_data.into_iter().enumerate() {
            for (c, cell) in row.values.into_iter().enumerate() {
                let Some(input) = cell.user_entered_value else {
                    continue;
                };
                let col = grid.start_column + c;
                let row = grid.start_row + r;
                if col >= MAX_COLS as usize || row >= MAX_ROWS as usize || cells.len() >= 50_000 {
                    return Err(
                        "This tab is too large. Use at most 50,000 entries within A1:ZZ100000."
                            .into(),
                    );
                }
                cells.insert(Pos::new(col as u32, row as u32), input);
            }
        }
        Ok(Remote {
            title: title.into(),
            cells,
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
}

#[derive(Deserialize)]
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
    fn cell(&self) -> Cell {
        let input = match self {
            Self::Text(s)
                if s.starts_with(['=', '\''])
                    || !matches!(value::parse_literal(s).0, Value::Text(_)) =>
            {
                format!("'{s}")
            }
            Self::Text(s) | Self::Formula(s) => s.clone(),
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
}

// Use the user's existing ADC setup. Never put the token on the command line or in a table.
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

fn request(token: &str, url: &str, range: Option<&str>) -> Result<Json, String> {
    let mut child = Command::new("/usr/bin/curl")
        .args([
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
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Couldn’t start the Google Sheets request.")?;
    let mut config = format!("header = \"Authorization: Bearer {token}\"\n");
    if let Some(range) = range {
        let query = Json::String(format!("ranges={range}"));
        config.push_str(&format!("url-query = {query}\n"));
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
    pending: Option<Receiver<Result<Remote, String>>>,
}

impl Default for Google {
    fn default() -> Self {
        Self {
            visible: false,
            address: TextEdit::new(""),
            error: None,
            pending: None,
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
        let (send, recv) = channel();
        self.google.pending = Some(recv);
        std::thread::spawn(move || {
            // Closing the bar drops the receiver and discards the import.
            let _ = send.send(tab.fetch());
        });
        tx.wake_at(tx.clock() + 0.1);
    }

    pub fn poll_google(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(recv) = &self.google.pending else {
            return false;
        };
        let result = match recv.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                tx.wake_at(clock + 0.1);
                return false;
            }
            Err(TryRecvError::Disconnected) => Err("Google Sheets import stopped.".into()),
        };
        self.google.pending = None;
        match result {
            Ok(remote) => {
                let mut sheet = Sheet::default();
                for (p, input) in remote.cells {
                    sheet.put(p, input.cell());
                }
                self.google = Google::default();
                self.new_doc(&remote.title, sheet, tx);
            }
            Err(e) => self.google.error = Some(e),
        }
        true
    }
}

pub fn bar(app: &App, t: &Theme) -> Option<El> {
    let g = &app.google;
    if !g.visible {
        return None;
    }
    let cancel = |s: &mut App, tx: &mut Tx| {
        s.google = Google::default();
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
                {"userEnteredValue":{"boolValue":true}}
            ]}]}]
        }]});
        let mut rt = crate::build(|| App::with(rune::prefs::Prefs::memory()))
            .headless_runtime((900.0, 600.0), rune::Env::new(false, 2.0));
        let before = rt.state.docs.len();
        let (send, recv) = channel();
        rt.state.google.pending = Some(recv);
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
}
