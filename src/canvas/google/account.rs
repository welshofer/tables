//! The sidebar holds only display data. A single background operation at a
//! time owns the Keychain record and any short-lived OAuth credentials.
use super::send::{self, Outgoing, Sent};
use super::{api, import::Import, oauth, review::Difference};
use crate::canvas::Canvas;
use rune::{AppHandle, FileDialogOptions, MessageButton, MessageDialog, TextEdit, Tx};
use security_framework::passwords::{PasswordOptions, generic_password, set_generic_password};
use security_framework_sys::base::errSecItemNotFound;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use uuid::Uuid;
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, &'static str>;
pub(super) const SERVICE: &str = "app.tables.google.sheets";
const ACCOUNT: &str = "desktop";
const KEYCHAIN_ERROR: &str =
    "Couldn’t access the Google Sheets entry in Keychain. Check Keychain access and try again.";
const CLIENT_ERROR: &str = "Choose the JSON file for a Google Desktop app OAuth client.";
pub(super) const SETUP: &str = "Set up a Google Desktop client first.";
pub(super) const OTHER_ACCOUNT: &str =
    "Sign in with the Google account this canvas came from to update it.";
const PREVIEW: &str = "Google Sheets is unavailable in a temporary preview.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Load,
    Resume,
    Configure,
    SignIn,
    Pick,
    Import,
    Update,
    Send,
    Disconnect,
}

impl Action {
    /// Setup and disconnecting are over in a moment, and what has been sent can't be called back.
    pub(super) fn can_stop(self) -> bool {
        !matches!(self, Self::Configure | Self::Disconnect | Self::Send)
    }
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    pub configured: bool,
    pub account: Option<String>,
    pub selected: Option<Spreadsheet>,
    pub files: Vec<File>,
    pub search: TextEdit,
    pub cursor: usize,
    pub busy: Option<Action>,
    pub error: Option<&'static str>,
    /// The open canvas is being updated, or something has to be fixed before it can be.
    pub updating: bool,
    // What a send takes along.
    outgoing: Option<Outgoing>,
    /// The table that a send makes a tab for.
    pub(super) adding: Option<Uuid>,
    /// What isn't the same in Google, while someone looks at it.
    pub(super) review: Option<Vec<Difference>>,
    account_id: Option<String>,
    handle: Option<AppHandle<Canvas>>,
    cancel: Arc<AtomicBool>,
    loaded: bool,
    /// How automatic sync is doing.
    pub(super) rounds: super::live::Rounds,
}

impl State {
    pub(super) fn handle(&self) -> Option<AppHandle<Canvas>> {
        self.handle.clone()
    }
}

// Drive's list endpoint returns only file metadata. Load the tabs and cells
// together when a user chooses an unlinked spreadsheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub id: String,
    pub name: String,
    pub editable: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Spreadsheet {
    pub id: String,
    pub name: String,
    pub tabs: Vec<String>,
    pub sheet_ids: Vec<i32>,
    pub editable: bool,
    pub version: u64,
}

#[derive(Serialize, Deserialize)]
pub struct Client {
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
}

#[derive(Serialize, Deserialize)]
struct Session {
    id: String,
    email: String,
    refresh_token: String,
    file_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Credentials {
    client: Client,
    session: Option<Session>,
}

impl Credentials {
    fn from_download(bytes: &[u8]) -> Result<Self> {
        // Import client identifiers only. Never take token endpoints or an
        // existing session from a user-selected configuration file.
        #[derive(Deserialize)]
        struct Download {
            installed: Client,
        }
        let Download { installed } = serde_json::from_slice(bytes).map_err(|_| CLIENT_ERROR)?;
        Self::from_client(installed)
    }

    fn from_client(client: Client) -> Result<Self> {
        if !client
            .client_id
            .strip_suffix(".apps.googleusercontent.com")
            .is_some_and(|prefix| {
                !prefix.is_empty()
                    && prefix
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return Err(CLIENT_ERROR);
        }
        Ok(Self {
            client,
            session: None,
        })
    }

    // A build can identify itself to Google without asking users to import a
    // developer's JSON. Never embed a secret or override a Keychain session.
    fn bundled(id: Option<&str>) -> Result<Option<Self>> {
        id.filter(|id| !id.is_empty())
            .map(|id| {
                Self::from_client(Client {
                    client_id: id.to_owned(),
                    client_secret: String::new(),
                })
            })
            .transpose()
    }

    pub(super) fn read(service: &str) -> Result<Option<Self>> {
        let options = PasswordOptions::new_generic_password(service, ACCOUNT);
        match generic_password(options) {
            Ok(data) => serde_json::from_slice(&Zeroizing::new(data))
                .map(Some)
                .map_err(|_| "The Google Sheets entry in Keychain is damaged."),
            Err(e) if e.code() == errSecItemNotFound && service == SERVICE => {
                Self::bundled(option_env!("TABLES_GOOGLE_CLIENT_ID"))
            }
            Err(e) if e.code() == errSecItemNotFound => Ok(None),
            Err(_) => Err(KEYCHAIN_ERROR),
        }
    }

    fn save(&self, service: &str) -> Result<()> {
        let data = Zeroizing::new(serde_json::to_vec(self).map_err(|_| KEYCHAIN_ERROR)?);
        set_generic_password(service, ACCOUNT, &data).map_err(|_| KEYCHAIN_ERROR)
    }

    fn accept(&mut self, user: api::User, token: Option<String>) -> Result<&mut Session> {
        // Email addresses can change. Drive's permission ID is the account
        // identity, including when reusing an earlier refresh token.
        match &mut self.session {
            Some(old) => {
                if old.id != user.id {
                    return Err("Choose the connected Google account or disconnect it first.");
                }
                old.email = user.email;
                if let Some(token) = token {
                    old.refresh_token = token;
                }
                Ok(old)
            }
            slot @ None => Ok(slot.insert(Session {
                id: user.id,
                email: user.email,
                refresh_token: token.ok_or("Google didn’t grant offline access. Sign in again.")?,
                file_id: None,
            })),
        }
    }

    pub(super) fn account(&self) -> Option<&String> {
        self.session.as_ref().map(|session| &session.id)
    }

    pub(super) fn access(&mut self, service: &str) -> Result<String> {
        let session = self.session.as_ref().ok_or("Sign in to Google first.")?;
        let tokens = api::refresh(&self.client, &session.refresh_token)?;
        let user = api::user(&tokens.access_token)?;
        let changed = user.email != session.email || tokens.refresh_token.is_some();
        self.accept(user, tokens.refresh_token)?;
        if changed {
            self.save(service)?;
        }
        Ok(tokens.access_token)
    }

    fn restore(&mut self, service: &str, display: &mut Display) -> Result<Option<String>> {
        let Some(session) = &self.session else {
            return Ok(None);
        };
        // On a network or authorization error keep Disconnect available.
        display.account = Some(session.email.clone());
        display.account_id = Some(session.id.clone());
        let access = self.access(service)?;
        if let Some(session) = &self.session {
            display.account = Some(session.email.clone());
        }
        Ok(Some(access))
    }
}

#[derive(Default)]
struct Display {
    configured: bool,
    account: Option<String>,
    account_id: Option<String>,
    files: Option<Vec<File>>,
    selected: Option<Spreadsheet>,
    warning: Option<&'static str>,
    download: Option<Import>,
    sent: Option<Sent>,
}

fn configure(path: &Path) -> Result<Credentials> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| "Couldn’t open the client file.")?;
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| CLIENT_ERROR)?;
    if bytes.len() > 65536 {
        return Err(CLIENT_ERROR);
    }
    Credentials::from_download(&bytes)
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled.");
    }
    Ok(())
}

fn run(
    service: &str,
    action: Action,
    path: Option<PathBuf>,
    selection: Option<(&str, &str)>,
    outgoing: Option<&Outgoing>,
    cancel: &AtomicBool,
    begin_import: impl FnOnce(&str) -> bool,
) -> Result<Display> {
    let stored = Credentials::read(service)?;
    let mut display = Display {
        configured: true,
        ..Display::default()
    };
    if action == Action::Configure {
        if stored.is_some_and(|c| c.session.is_some()) {
            return Err("Disconnect the current account before changing setup.");
        }
        let credentials = configure(path.as_deref().ok_or(CLIENT_ERROR)?)?;
        credentials.save(service)?;
        return Ok(display);
    }
    let Some(mut credentials) = stored else {
        return if matches!(action, Action::Load | Action::Resume) {
            Ok(Display::default())
        } else {
            Err(SETUP)
        };
    };
    let mut access = None;
    match action {
        Action::Load | Action::Resume => {
            match credentials.restore(service, &mut display) {
                Ok(token) => access = token,
                Err(error) => display.warning = Some(error),
            }
            // A removed last selection must never prevent browsing other files.
            if action == Action::Resume
                && let (Some(token), Some(session)) = (&access, &credentials.session)
                && let Some(id) = &session.file_id
            {
                match api::spreadsheet(token, id) {
                    Ok(file) => display.selected = Some(file),
                    Err(error) => display.warning = Some(error),
                }
            }
        }
        Action::Import | Action::Update | Action::Send => {
            let (account_id, id) = selection.ok_or("Choose a spreadsheet to import.")?;
            if credentials
                .session
                .as_ref()
                .is_none_or(|s| s.id != account_id)
            {
                return Err(match action {
                    Action::Import => {
                        "The connected account changed. Refresh your spreadsheet list."
                    }
                    _ => OTHER_ACCOUNT,
                });
            }
            let access = credentials.access(service)?;
            check_cancel(cancel)?;
            let session = credentials.session.as_mut().ok_or(api::SIGN_IN)?;
            let read = || api::download(&access, id, session.id.clone());
            let import = match outgoing {
                None => read()?,
                Some(out) => {
                    let write = |body: &_| api::write(&access, id, body);
                    let (import, sent) = send::send(out, read, write)?;
                    display.sent = Some(sent);
                    import
                }
            };
            // Google has what was sent, whatever goes wrong from here on.
            let sent = display.sent.is_some();
            if !sent {
                check_cancel(cancel)?;
            }
            display.account = Some(session.email.clone());
            display.account_id = Some(session.id.clone());
            display.selected = Some(import.file.clone());
            display.download = Some(import);
            if session.file_id.as_deref() != Some(id) {
                session.file_id = Some(id.to_owned());
                let saved = credentials.save(service);
                if !sent {
                    saved?;
                }
            }
        }
        Action::SignIn | Action::Pick => {
            let grant = oauth::authorize(
                &credentials.client.client_id,
                action == Action::Pick,
                cancel,
            )?;
            check_cancel(cancel)?;
            let tokens = api::exchange(&credentials.client, &grant)?;
            check_cancel(cancel)?;
            let user = api::user(&tokens.access_token)?;
            let session = credentials.accept(user, tokens.refresh_token)?;
            check_cancel(cancel)?;
            display.account = Some(session.email.clone());
            display.account_id = Some(session.id.clone());
            if let Some(id) = grant.file_id {
                match api::spreadsheet(&tokens.access_token, &id) {
                    Ok(file) => {
                        session.file_id = Some(file.id.clone());
                        display.selected = Some(file);
                    }
                    Err(error) => display.warning = Some(error),
                }
            }
            check_cancel(cancel)?;
            credentials.save(service)?;
            access = Some(tokens.access_token);
        }
        Action::Disconnect => {
            credentials.session = None;
            credentials.save(service)?;
        }
        Action::Configure => unreachable!(),
    }
    // Reuse the access token from restoration or sign-in for the whole list.
    if matches!(action, Action::Load | Action::SignIn)
        && let Some(token) = &access
    {
        match api::list_spreadsheets(token, cancel) {
            Ok(files) => display.files = Some(files),
            Err(error) => display.warning = Some(error),
        }
    }
    // Keep the grant in this worker. A fresh pick or an explicit resume can
    // read the grid without another Keychain prompt or OAuth refresh.
    if matches!(action, Action::Pick | Action::Resume)
        && let (Some(token), Some(session), Some(file)) =
            (access, &credentials.session, &display.selected)
        && !cancel.load(Ordering::Acquire)
        && begin_import(&file.id)
    {
        match api::download(&token, &file.id, session.id.clone()) {
            Ok(import) => {
                display.selected = Some(import.file.clone());
                display.download = Some(import);
            }
            Err(error) => display.warning = Some(error),
        }
    }
    Ok(display)
}

impl Canvas {
    pub(in crate::canvas) fn with_google(mut self, handle: AppHandle<Self>) -> Self {
        match std::env::args().nth(2).as_deref() {
            Some("--import-selected") => handle.update(|s, tx| {
                s.google.open = true;
                s.google_action(Action::Resume, tx);
            }),
            Some("--google-sheets") => handle.update(Self::google_open),
            _ => (),
        }
        self.google.handle = Some(handle);
        self.live_start();
        self
    }

    pub(in crate::canvas) fn google_open(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        tx.blur();
        self.google.open = true;
        self.google.updating = false;
        self.google.review = None;
        self.google.search.clear();
        self.google.cursor = 0;
        tx.scroll_to_instant("google-list", 0.0, 0.0);
        if !self.google.loaded && self.google.handle.is_some() {
            self.google_action(Action::Load, tx);
        }
        tx.instant();
    }

    pub(in crate::canvas) fn google_close(&mut self, tx: &mut Tx) {
        // Google may already have the changes. Stay to say so.
        if self.google.busy == Some(Action::Send) {
            return;
        }
        self.google_cancel(tx);
        self.google.open = false;
        self.google.review = None;
        tx.instant();
    }

    /// Brings in what changed in Google since this canvas last agreed with it.
    pub(in crate::canvas) fn google_update(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        tx.blur();
        self.google_sync(Action::Update, None, tx);
    }

    /// Sends every edit in the comparison that can be sent.
    pub(super) fn google_send(&mut self, tx: &mut Tx) {
        self.google_sync(Action::Send, self.project().google_outgoing(), tx);
    }

    pub(super) fn google_sync(&mut self, action: Action, outgoing: Option<Outgoing>, tx: &mut Tx) {
        let Some(link) = &self.project().google else {
            return;
        };
        let selection = (link.account_id.clone(), link.spreadsheet_id.clone());
        if self.google.busy.is_none() {
            self.google_turning(outgoing.as_ref());
        }
        let g = &mut self.google;
        g.open = true;
        g.updating = true;
        g.review = None;
        g.error = None;
        if g.handle.is_none() {
            g.error = Some(PREVIEW);
        } else if g.busy.is_none() {
            // One request at a time. Otherwise an update starts when the last one ends.
            g.busy = Some(action);
            g.outgoing = outgoing;
            self.google_start(action, None, Some(selection));
        }
        tx.instant();
    }

    pub(in crate::canvas) fn google_address(&self) -> Option<String> {
        let p = self.project();
        let id = &p.google.as_ref()?.spreadsheet_id;
        let tab = p.tables[p.active.0].sheet_id;
        let tab = tab.map_or_else(String::new, |tab| format!("#gid={tab}"));
        let url = format!("https://docs.google.com/spreadsheets/d/{id}/edit{tab}");
        api::valid_file_id(id).then_some(url)
    }

    pub(in crate::canvas) fn google_cancel(&mut self, tx: &mut Tx) {
        // Before the first Keychain lookup completes we don't know whether
        // setup is needed. Don't send a signed-in user to the JSON chooser.
        let first = self.google.busy == Some(Action::Load) && !self.google.configured;
        if first || self.google.updating {
            self.google.open = false;
        }
        self.google.updating = false;
        if self.google.busy.is_some_and(Action::can_stop) {
            self.google.cancel.store(true, Ordering::Release);
        }
        tx.instant();
    }

    pub(in crate::canvas) fn google_open_file(&mut self, index: usize, tx: &mut Tx) {
        if let Some(file) = self.google.files.get(index) {
            self.google_open_id(file.id.clone(), tx);
        }
    }

    fn google_open_id(&mut self, id: String, tx: &mut Tx) {
        if self.google.busy.is_some() || !self.google.open {
            return;
        }
        match self.google_existing(&id) {
            // Local navigation needs neither a token nor a network request.
            Ok(Some(index)) => return self.google_show(index, tx),
            Err(error) => self.google.error = Some(error),
            Ok(None) if self.google.handle.is_none() => {
                self.google.error = Some(PREVIEW);
            }
            Ok(None) => {
                self.google.error = None;
                self.google.busy = Some(Action::Import);
                let account = self.google.account_id.clone();
                self.google_start(Action::Import, None, account.map(|account| (account, id)));
            }
        }
        tx.instant();
    }

    pub(in crate::canvas) fn google_action(&mut self, action: Action, tx: &mut Tx) {
        if self.google.busy.is_some() || !self.google.open {
            return;
        }
        if action == Action::Import {
            if let Some(file) = &self.google.selected {
                self.google_open_id(file.id.clone(), tx);
            }
            return;
        }
        if self.google.handle.is_none() {
            self.google.error = Some(PREVIEW);
            return;
        }
        if action == Action::Disconnect {
            let answer = MessageDialog::new("Disconnect Google Sheets on this Mac?")
                .detail("Tables will remove the saved account and refresh token from Keychain. Your files and Google permissions will stay unchanged.")
                .button(MessageButton::destructive("Disconnect"))
                .button(MessageButton::cancel("Cancel"))
                .try_show();
            if answer.clicked() != Some(0) {
                return;
            }
        }
        if action != Action::SignIn {
            self.google.error = None;
        }
        self.google.busy = Some(action);
        if action == Action::Configure {
            tx.open_file(
                FileDialogOptions {
                    title: "Choose Google Desktop client JSON".into(),
                    filters: vec![("Google OAuth client".into(), vec!["json".into()])],
                    ..Default::default()
                },
                |s: &mut Self, picked, _| match picked {
                    Ok(Some(path)) => s.google_start(Action::Configure, Some(path), None),
                    other => {
                        s.google.busy = None;
                        if other.is_err() {
                            s.google.error = Some("Couldn’t open the file chooser.");
                        }
                    }
                },
            );
        } else {
            self.google_start(action, None, None);
        }
        tx.instant();
    }

    fn google_completed(&mut self, action: Action, result: Result<Display>, tx: &mut Tx) {
        let cancelled = self.google.cancel.load(Ordering::Acquire);
        if cancelled {
            self.google.busy = None;
            self.google.loaded = false;
            if self.google.updating {
                self.google_update(tx);
            }
            tx.instant();
            return;
        }
        let picked = matches!(action, Action::Pick | Action::Resume)
            && result
                .as_ref()
                .is_ok_and(|d| d.selected.is_some() && d.warning.is_none());
        let sent = result.as_ref().ok().and_then(|display| display.sent);
        // Only without an answer can a new tab be there after all.
        let refused = match (&result, sent) {
            (Err(error), _) => *error != send::UNSURE,
            (_, sent) => sent == Some(Sent::Stale),
        };
        if let Some(table) = self.google.adding.take_if(|_| action == Action::Send) {
            for p in self.projects.iter_mut().chain(&mut self.deleted) {
                p.google_tried(table, refused);
            }
        }
        let import = self.google.finish(result);
        if self.google.open {
            if matches!(action, Action::SignIn | Action::Pick) {
                tx.focus_window("main");
            }
            if self.google.updating && !matches!(action, Action::Update | Action::Send) {
                // This was only in the way, like signing in first.
                if self.google.error.is_none() {
                    self.google_update(tx);
                }
            } else if let Some(import) = import {
                let result = match action {
                    Action::Update | Action::Send => self.google_merge(&import, sent, tx),
                    _ => self.google_import(import, tx),
                };
                self.google.error = result.err();
            } else if picked {
                // A linked file needs only a switch to its existing canvas.
                self.google_action(Action::Import, tx);
            }
        }
        // The list of files is still to be read.
        self.google.loaded &= !matches!(action, Action::Update | Action::Send);
        if action == Action::Resume {
            self.google.loaded = false;
            if let Some(error) = self.google.error {
                eprintln!("Could not open the last spreadsheet. {error}");
            } else if self.google.selected.is_none() {
                eprintln!("No saved spreadsheet selection. Choose a spreadsheet in Tables.");
            }
        } else if action == Action::Load
            && std::env::args().nth(2).as_deref() == Some("--google-sheets")
        {
            if let Some(error) = self.google.error {
                eprintln!("Could not load spreadsheets. {error}");
            } else if self.google.account.is_some() {
                let count = self.google.files.len();
                let suffix = if count == 1 { "" } else { "s" };
                eprintln!("Loaded {count} authorized spreadsheet{suffix}.");
            } else {
                eprintln!("Open Google Sheets in Tables to complete sign-in.");
            }
        }
        tx.instant();
    }
}

impl State {
    fn finish(&mut self, result: Result<Display>) -> Option<Import> {
        self.busy = None;
        match result {
            Ok(display) => {
                // Retry restoration on the next open after a transient error.
                self.loaded = display.warning.is_none();
                if display.account.is_none() || self.account_id != display.account_id {
                    self.files.clear();
                    self.search.clear();
                }
                if let Some(files) = display.files {
                    self.files = files;
                } else if let Some(last) = &display.selected {
                    // Google Picker can grant a new file between list refreshes.
                    self.files.retain(|f| f.id != last.id);
                    self.files.insert(
                        0,
                        File {
                            id: last.id.clone(),
                            name: last.name.clone(),
                            editable: last.editable,
                        },
                    );
                }
                self.cursor = 0;
                self.account_id = display.account_id;
                self.configured = display.configured;
                self.account = display.account;
                self.selected = display.selected;
                self.error = display.warning;
                display.download
            }
            // Failed or cancelled picks preserve the previous selection.
            Err(error) => {
                if error != oauth::CANCELLED && !self.cancel.load(Ordering::Acquire) {
                    self.error = Some(error);
                }
                None
            }
        }
    }
}

impl Canvas {
    fn google_start(
        &mut self,
        action: Action,
        path: Option<PathBuf>,
        selection: Option<(String, String)>,
    ) {
        let outgoing = self.google.outgoing.take();
        let handle = self.google.handle.clone().unwrap();
        self.google.cancel = Arc::default();
        let cancel = self.google.cancel.clone();
        let linked: HashSet<_> = self
            .projects
            .iter()
            .chain(&self.deleted)
            .filter_map(|p| p.google.as_ref().map(|link| link.spreadsheet_id.clone()))
            .collect();
        std::thread::spawn(move || {
            let _turn = super::live::turn();
            let result = run(
                SERVICE,
                action,
                path,
                selection.as_ref().map(|(account, id)| (&**account, &**id)),
                outgoing.as_ref(),
                &cancel,
                |id| {
                    if linked.contains(id) {
                        return false;
                    }
                    handle.update(|s, tx| {
                        if s.google.open && !s.google.cancel.load(Ordering::Acquire) {
                            s.google.busy = Some(Action::Import);
                            tx.focus_window("main");
                            tx.instant();
                        }
                    });
                    true
                },
            );
            handle.update(move |s, tx| {
                s.google_completed(action, result, tx);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENT: &[u8] = br#"{
        "installed": {
            "client_id": "123-example.apps.googleusercontent.com",
            "client_secret": "fixture",
            "token_uri": "https://example.invalid/never-use"
        },
        "session": {"refresh_token": "never-import"}
    }"#;

    fn user(id: &str) -> api::User {
        api::User {
            id: id.into(),
            email: "test@example.com".into(),
        }
    }

    #[test]
    fn builds_can_supply_a_public_desktop_id_without_embedding_a_secret() {
        let id = "123-example.apps.googleusercontent.com";
        assert!(Credentials::bundled(None).unwrap().is_none());
        assert!(Credentials::bundled(Some("")).unwrap().is_none());
        assert!(Credentials::bundled(Some("unknown")).is_err());
        let c = Credentials::bundled(Some(id)).unwrap().unwrap();
        assert_eq!(c.client.client_id, id);
        assert!(c.client.client_secret.is_empty() && c.session.is_none());
    }

    #[test]
    fn setup_reads_only_installed_client_identifiers() {
        let c = Credentials::from_download(CLIENT).unwrap();
        assert!(c.session.is_none());
        assert_eq!(c.client.client_secret, "fixture");
        let saved = serde_json::to_string(&c).unwrap();
        assert!(!saved.contains("example.invalid") && !saved.contains("never-import"));
        for bad in [
            r#"{"web":{"client_id":"web.apps.googleusercontent.com"}}"#,
            r#"{"installed":{"client_id":"unrelated"}}"#,
            r#"{"installed":{"client_id":".apps.googleusercontent.com"}}"#,
            r#"{"type":"service_account","private_key":"fixture"}"#,
        ] {
            assert_eq!(
                Credentials::from_download(bad.as_bytes()).err(),
                Some(CLIENT_ERROR)
            );
        }
    }

    #[test]
    fn token_rotation_keeps_the_selected_file_and_refuses_a_different_account() {
        let mut c = Credentials::from_download(CLIENT).unwrap();
        assert!(c.accept(user("first"), None).is_err());
        let session = c.accept(user("first"), Some("one".into())).unwrap();
        session.file_id = Some("sheet".into());
        assert!(c.accept(user("other"), Some("wrong".into())).is_err());
        let session = c.accept(user("first"), None).unwrap();
        assert_eq!(session.refresh_token, "one");
        let session = c.accept(user("first"), Some("two".into())).unwrap();
        assert_eq!(session.file_id.as_deref(), Some("sheet"));
        assert_eq!(session.refresh_token, "two");
    }

    #[test]
    fn cancelling_a_pick_keeps_the_previous_selection_and_recovery_can_retry() {
        let mut rt =
            crate::canvas::build().headless_runtime((840.0, 500.0), rune::Env::new(false, 2.0));
        let state = &mut rt.state.google;
        state.open = true;
        state.busy = Some(Action::Pick);
        state.account = Some("account".into());
        state.selected = Some(Spreadsheet {
            id: "existing".into(),
            name: "Budget".into(),
            tabs: vec!["January".into()],
            sheet_ids: vec![0],
            editable: true,
            version: 1,
        });
        rt.frame(1.0 / 60.0);
        rt.click("google-cancel");
        let state = &mut rt.state.google;
        assert!(check_cancel(&state.cancel).is_err());
        state.finish(Err("cancelled"));
        assert!(state.busy.is_none() && state.error.is_none());
        assert_eq!(state.selected.as_ref().unwrap().id, "existing");
        state.finish(Ok(Display {
            account: Some("account".into()),
            warning: Some("offline"),
            configured: true,
            selected: None,
            download: None,
            ..Display::default()
        }));
        assert!(!state.loaded);
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("google-disconnect").is_some());
        assert!(rt.find("google-retry").is_some());
        assert!(rt.find("google-sign-in").is_none());
    }

    #[test]
    #[ignore = "uses an isolated temporary entry in the local macOS Keychain"]
    fn temporary_keychain_roundtrip_and_disconnect() {
        struct Temporary(String);
        impl Drop for Temporary {
            fn drop(&mut self) {
                let _ = security_framework::passwords::delete_generic_password(&self.0, ACCOUNT);
            }
        }
        let temp = Temporary(format!("app.tables.test.{}", uuid::Uuid::new_v4()));
        let service = &temp.0;
        let cancel = AtomicBool::new(false);
        assert!(
            !run(service, Action::Load, None, None, None, &cancel, |_| false)
                .unwrap()
                .configured
        );
        let mut c = Credentials::from_download(CLIENT).unwrap();
        c.save(service).unwrap();
        assert!(
            run(service, Action::Load, None, None, None, &cancel, |_| false)
                .unwrap()
                .configured
        );
        c.accept(user("first"), Some("synthetic token".into()))
            .unwrap()
            .file_id = Some("id".into());
        c.save(service).unwrap();
        let saved = Credentials::read(service)
            .unwrap()
            .unwrap()
            .session
            .unwrap();
        assert_eq!(saved.file_id.as_deref(), Some("id"));
        assert_eq!(saved.refresh_token, "synthetic token");
        assert_eq!(
            run(
                service,
                Action::Import,
                None,
                Some(("another-account", "id")),
                None,
                &cancel,
                |_| false
            )
            .err(),
            Some("The connected account changed. Refresh your spreadsheet list.")
        );
        run(
            service,
            Action::Disconnect,
            None,
            None,
            None,
            &cancel,
            |_| false,
        )
        .unwrap();
        let saved = Credentials::read(service).unwrap().unwrap();
        assert!(saved.session.is_none());
        assert_eq!(saved.client.client_id, c.client.client_id);
        security_framework::passwords::delete_generic_password(service, ACCOUNT).unwrap();
        assert!(Credentials::read(service).unwrap().is_none());
    }
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod import_tests;
#[cfg(test)]
#[path = "merge_tests.rs"]
mod merge_tests;
