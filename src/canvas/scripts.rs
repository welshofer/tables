//! Scripts are documents in the library, with their own text-editing undo.

use super::{Canvas, names};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{
    Align, El, Key, KeyEvent, PointerPress, PopupItem, PopupMenu, ScrollSpec, TextEdit,
    TextHighlight, Tx, col, icon, row, text, text_input,
};
use rune_kit::{CodeEditor, GutterMarker, MarkerTone};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Script {
    pub id: Uuid,
    pub name: String,
    pub source: String,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub shortcut: u8,
}

pub(super) struct Editor {
    pub id: Uuid,
    pub name: TextEdit,
    pub source: TextEdit,
    pub output: String,
    pub error: Option<(u32, String)>,
    naming: bool,
    finding: bool,
    query: TextEdit,
    pub(super) message: String,
}

impl Editor {
    pub(super) fn new(id: Uuid, name: &str, source: &str) -> Self {
        Self {
            id,
            name: TextEdit::new(name),
            source: TextEdit::new(source),
            output: String::new(),
            error: None,
            naming: false,
            finding: false,
            query: TextEdit::new(""),
            message: String::new(),
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    pub saved: Vec<Script>,
    pub editor: Option<Editor>,
    pub choice: bool,
    /// Files to open when the script is done, and where they were dropped.
    pub files: Vec<(Vec<PathBuf>, Option<[f32; 2]>)>,
    #[cfg(target_os = "macos")]
    pub run: Option<super::script_run::Run>,
    #[cfg(target_os = "macos")]
    pub calling: bool,
    #[cfg(target_os = "macos")]
    pub agent_run: bool,
    #[cfg(target_os = "macos")]
    pub agent_client: Option<String>,
    #[cfg(target_os = "macos")]
    pub last: Option<serde_json::Value>,
    /// What waits for the script that runs, in AppleScript.
    #[cfg(target_os = "macos")]
    pub asked: Option<super::applescript::Asked>,
}

impl State {
    #[cfg(target_os = "macos")]
    pub(super) fn output(&self) -> serde_json::Value {
        if !self.running()
            && let Some(last) = &self.last
        {
            return last.clone();
        }
        let Some(e) = &self.editor else {
            return self.last.clone().unwrap_or_else(
                || serde_json::json!({"running":false,"script":null,"output":"","error":null}),
            );
        };
        serde_json::json!({
            "running":self.running(),"script":e.id,"name":e.name.text,"output":e.output,
            "needs_choice":self.choice,
            "error":e.error.as_ref().map(|(line,message)| serde_json::json!({"line":line,"message":message})),
        })
    }

    pub(super) fn running(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.run.is_some();
        #[cfg(not(target_os = "macos"))]
        false
    }
}

impl Canvas {
    pub(super) fn new_script(&mut self, tx: &mut Tx) {
        if self.scripts.running() || self.scripts.choice {
            return;
        }
        self.commit_script_name(tx);
        let name = (1..)
            .map(|n| format!("Script {n}"))
            .find(|name| {
                !self
                    .scripts
                    .saved
                    .iter()
                    .any(|s| !s.deleted && names::same(&s.name, name))
            })
            .unwrap();
        let script = Script {
            id: Uuid::new_v4(),
            name,
            source: "print(canvas.name);\n".into(),
            deleted: false,
            shortcut: 0,
        };
        let id = script.id;
        self.scripts.saved.push(script);
        self.changed();
        self.edit_script(id, tx);
    }

    pub(super) fn edit_script(&mut self, id: Uuid, tx: &mut Tx) {
        if self.scripts.running() || self.scripts.choice {
            return;
        }
        if self.scripts.editor.as_ref().is_some_and(|e| e.id == id) {
            self.commit_script_name(tx);
            tx.focus_in("script-code", "input", false);
            return;
        }
        self.commit_script_name(tx);
        self.save_script(tx);
        self.end_rename(true);
        self.finish(true, tx);
        let Some(script) = self.scripts.saved.iter().find(|s| s.id == id) else {
            return;
        };
        self.scripts.editor = Some(Editor::new(id, &script.name, &script.source));
        tx.focus_in("script-code", "input", false);
        tx.instant();
    }

    pub(super) fn resolve_script(&mut self, keep: bool, tx: &mut Tx) {
        if !self.scripts.choice {
            return;
        }
        self.end_script_step(keep, tx);
        self.scripts.choice = false;
        if let Some(e) = &mut self.scripts.editor {
            e.message = if keep {
                "Kept the script’s changes."
            } else {
                "Undid the script’s changes."
            }
            .into();
        }
        #[cfg(target_os = "macos")]
        {
            self.scripts.last = None;
            self.scripts.last = Some(self.scripts.output());
            if self.scripts.agent_run {
                self.scripts.agent_run = false;
                self.scripts.editor = None;
                tx.blur();
            }
        }
        tx.instant();
    }

    pub(super) fn script_name_error(&self) -> Option<&'static str> {
        if self.script_deleted() {
            return None;
        }
        let e = self.scripts.editor.as_ref()?;
        if !self.scripts.saved.iter().any(|s| s.id == e.id) {
            return None;
        }
        let name = e.name.text.trim();
        if name.is_empty() {
            return Some("Enter a name for the script.");
        }
        self.scripts
            .saved
            .iter()
            .any(|s| !s.deleted && s.id != e.id && names::same(&s.name, name))
            .then_some("That script name is already in use. Choose another name.")
    }

    pub(super) fn save_script(&mut self, _tx: &mut Tx) {
        let Some(e) = &mut self.scripts.editor else {
            return;
        };
        let Some(script) = self.scripts.saved.iter_mut().find(|s| s.id == e.id) else {
            return;
        };
        if script.deleted {
            return;
        }
        if script.source != e.source.text {
            e.error = None;
        }
        script.source.clone_from(&e.source.text);
        self.changed();
    }

    pub(super) fn commit_script_name(&mut self, tx: &mut Tx) {
        let valid = self.script_name_error().is_none();
        if valid
            && let Some(e) = &self.scripts.editor
            && let Some(script) = self
                .scripts
                .saved
                .iter_mut()
                .find(|s| s.id == e.id && !s.deleted)
        {
            script.name = e.name.text.trim().into();
        }
        if valid && let Some(e) = &mut self.scripts.editor {
            e.naming = false;
        }
        self.save_script(tx);
    }

    pub(super) fn close_script(&mut self, tx: &mut Tx) {
        if self.scripts.choice || self.scripts.running() && self.script_changed() {
            #[cfg(target_os = "macos")]
            self.stop_script(tx);
            tx.announce(
                "Choose Keep Changes or Undo Changes before closing the script.",
                rune::LiveRegion::Polite,
            );
            return;
        }
        if self.history.grouped() {
            self.end_script_step(true, tx);
        }
        #[cfg(target_os = "macos")]
        {
            let running = self.scripts.running();
            self.stop_script(tx);
            self.scripts.run = None;
            if let Some(asked) = self.scripts.asked.take() {
                asked.stopped();
            }
            if running {
                if let Some(e) = &mut self.scripts.editor {
                    e.error = Some((0, "The script was stopped.".into()));
                    e.output
                        .push_str("The script was stopped. Changes already made were kept.\n");
                }
                self.scripts.last = None;
                self.scripts.last = Some(self.scripts.output());
            }
            self.scripts.agent_run = false;
        }
        self.commit_script_name(tx);
        self.scripts.editor = None;
        let p = self.project();
        let (i, at) = (p.active.0, p.cell());
        tx.focus(format!("table-{i}-{at}"), true);
        tx.instant();
    }

    fn dismiss_script(&mut self, tx: &mut Tx) {
        self.script_key(&KeyEvent::from(Key::Escape), tx);
    }

    pub(super) fn copy_script(&mut self, tx: &mut Tx) {
        self.commit_script_name(tx);
        if let Some(e) = &mut self.scripts.editor {
            tx.copy(e.source.text.clone());
            let command = std::env::current_exe().ok().and_then(|p| {
                p.to_str().map(|path| {
                    format!("pbpaste | '{}' --canvas run -", path.replace('\'', "'\\''"))
                })
            });
            e.message = match command {
                Some(command) => format!("Copied the script. Close this editor, then run “{command}” in Terminal."),
                None => "Copied the script. Close this editor and follow the Command Line instructions in the manual.".into(),
            };
            tx.announce(e.message.clone(), rune::LiveRegion::Polite);
        }
    }

    pub(super) fn script_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.scripts.editor.is_none() || self.menu.is_some() {
            return false;
        }
        match ev.key {
            Key::Escape if self.scripts.choice => {
                tx.announce(
                    "Choose Keep Changes or Undo Changes.",
                    rune::LiveRegion::Polite,
                );
            }
            #[cfg(target_os = "macos")]
            Key::Command('r') => self.run_script(tx),
            Key::Command('s') => self.commit_script_name(tx),
            Key::Command('f') => {
                self.scripts.editor.as_mut().unwrap().finding = true;
                tx.focus("script-find", true);
            }
            Key::Command('z') if self.script_deleted() && tx.focused() != Some("script-find") => {
                self.recover_script(tx)
            }
            Key::Enter if tx.focused() == Some("script-name") => {
                self.commit_script_name(tx);
                tx.focus_in("script-code", "input", false);
            }
            Key::Escape if self.scripts.editor.as_ref().unwrap().naming => {
                let e = self.scripts.editor.as_mut().unwrap();
                e.name = TextEdit::new(
                    &self
                        .scripts
                        .saved
                        .iter()
                        .find(|s| s.id == e.id)
                        .unwrap()
                        .name,
                );
                e.naming = false;
                tx.focus_in("script-code", "input", false);
            }
            Key::Enter if tx.focused() == Some("script-find") => self.find_script(tx),
            Key::Command('g') => self.find_script(tx),
            #[cfg(target_os = "macos")]
            Key::Escape if self.scripts.running() => self.stop_script(tx),
            Key::Escape if self.scripts.editor.as_ref().unwrap().finding => {
                self.scripts.editor.as_mut().unwrap().finding = false;
                tx.focus_in("script-code", "input", false);
            }
            Key::Escape => self.close_script(tx),
            _ => return false,
        }
        true
    }

    pub(super) fn script_deleted(&self) -> bool {
        self.scripts
            .editor
            .as_ref()
            .is_some_and(|e| self.scripts.saved.iter().any(|s| s.id == e.id && s.deleted))
    }

    pub(super) fn recover_script(&mut self, tx: &mut Tx) {
        if let Some(e) = &self.scripts.editor {
            self.script_action(e.id, "recover", tx);
        }
    }

    pub(super) fn script_action(&mut self, id: Uuid, action: &str, tx: &mut Tx) {
        if self.scripts.running() || self.scripts.choice {
            return;
        }
        self.commit_script_name(tx);
        let Some(i) = self.scripts.saved.iter().position(|s| s.id == id) else {
            return;
        };
        if self.scripts.saved[i].deleted && action != "recover" {
            return;
        }
        match action {
            "rename" => {
                self.edit_script(id, tx);
                let e = self.scripts.editor.as_mut().unwrap();
                e.naming = true;
                e.name.set_selection(0, e.name.text.len());
                tx.focus("script-name", false);
            }
            "duplicate" => {
                let mut copy = self.scripts.saved[i].clone();
                copy.id = Uuid::new_v4();
                copy.deleted = false;
                copy.shortcut = 0;
                copy.name = self.copy_script_name(&copy.name);
                let id = copy.id;
                self.scripts.saved.push(copy);
                self.edit_script(id, tx);
            }
            "delete" => {
                self.scripts.saved[i].deleted = true;
                self.scripts.editor.as_mut().unwrap().name =
                    TextEdit::new(&self.scripts.saved[i].name);
                self.scripts.editor.as_mut().unwrap().naming = false;
                self.scripts.editor.as_mut().unwrap().message =
                    "This script is in Recently Deleted.".into();
            }
            "recover" => {
                if !self.scripts.saved[i].deleted {
                    return;
                }
                if self
                    .scripts
                    .saved
                    .iter()
                    .any(|s| !s.deleted && names::same(&s.name, &self.scripts.saved[i].name))
                {
                    self.scripts.saved[i].name = self.copy_script_name(&self.scripts.saved[i].name);
                }
                self.scripts.saved[i].deleted = false;
                let slot = self.scripts.saved[i].shortcut;
                if slot != 0
                    && self
                        .scripts
                        .saved
                        .iter()
                        .any(|s| s.id != id && !s.deleted && s.shortcut == slot)
                {
                    self.scripts.saved[i].shortcut = 0;
                }
                if let Some(e) = self.scripts.editor.as_mut().filter(|e| e.id == id) {
                    e.name = TextEdit::new(&self.scripts.saved[i].name);
                    e.message.clear();
                }
                self.edit_script(id, tx);
            }
            _ => return,
        }
        self.changed();
        tx.instant();
    }

    fn copy_script_name(&self, name: &str) -> String {
        (1..)
            .map(|n| {
                if n == 1 {
                    format!("{name} Copy")
                } else {
                    format!("{name} Copy {n}")
                }
            })
            .find(|name| {
                !self
                    .scripts
                    .saved
                    .iter()
                    .any(|s| !s.deleted && names::same(&s.name, name))
            })
            .unwrap()
    }

    fn script_options(&mut self, id: Uuid, tx: &mut Tx) {
        if self.scripts.running() {
            return;
        }
        self.edit_script(id, tx);
        let menu = PopupMenu::new()
            .submenu_enabled("Shortcut", self.script_shortcuts(id), true)
            .item(PopupItem::new("rename", "Rename…"))
            .item(PopupItem::new("duplicate", "Duplicate"))
            .item(PopupItem::new("delete", "Delete").destructive(true));
        tx.popup_menu(
            menu,
            format!("script-edit-{id}"),
            move |s: &mut Canvas, picked, tx| {
                if let Some(picked) = picked {
                    if let Some(slot) = picked
                        .strip_prefix("shortcut:")
                        .and_then(|s| s.parse().ok())
                    {
                        s.set_script_shortcut(id, slot, tx);
                    } else {
                        s.script_action(id, picked, tx);
                    }
                }
            },
        );
    }

    fn find_script(&mut self, tx: &mut Tx) {
        let Some(e) = &mut self.scripts.editor else {
            return;
        };
        if e.query.text.is_empty() {
            return;
        }
        let hits: Vec<_> = e
            .source
            .text
            .match_indices(&e.query.text)
            .map(|(at, _)| at)
            .collect();
        let next = hits
            .iter()
            .copied()
            .find(|&at| at >= e.source.focus)
            .or_else(|| hits.first().copied());
        if let Some(at) = next {
            e.source.set_selection(at, at + e.query.text.len());
            e.message = format!(
                "Match {} of {}.",
                hits.iter().position(|&hit| hit == at).unwrap() + 1,
                hits.len()
            );
            tx.focus("script-find", false);
            tx.scroll_into_view_in("script-code", "script-match");
        } else {
            e.message = "No matches. Try different text.".into();
            tx.announce(e.message.clone(), rune::LiveRegion::Polite);
        }
        tx.instant();
    }
}

pub(super) fn panel(s: &Canvas, t: &Theme, w: f32, h: f32) -> Option<El> {
    let e = s.scripts.editor.as_ref()?;
    let id = e.id;
    let deleted = s.script_deleted();
    let name = text_input(&e.name, font(14.0, 550.0))
        .key("script-name")
        .label("Script Name")
        .single_line()
        .read_only(s.scripts.running() || s.scripts.choice)
        .grow(1.0)
        .min_w(0.0)
        .h(30.0)
        .color(t.text)
        .on_edit_opt(|s: &mut Canvas| s.scripts.editor.as_mut().map(|e| &mut e.name))
        .on_input_change(Canvas::save_script)
        .on_focus_lost(|s: &mut Canvas, tx| {
            if s.script_guide.is_none() {
                s.commit_script_name(tx);
            }
        })
        .on_input_key(Canvas::script_key);
    let name = if e.naming {
        name
    } else {
        text(
            s.scripts
                .saved
                .iter()
                .find(|script| script.id == id)
                .map(|script| script.name.clone())
                .unwrap_or_else(|| e.name.text.clone()),
        )
        .key("script-title")
        .font(font(14.0, 600.0))
        .color(t.text)
        .grow(1.0)
        .min_w(0.0)
        .h(30.0)
        .align_y(Align::Center)
        .truncate()
        .on_double_press(move |s: &mut Canvas, tx: &mut Tx| s.script_action(id, "rename", tx))
    };
    let query = text_input(&e.query, font(13.0, 400.0))
        .key("script-find")
        .label("Find in Script")
        .placeholder("Find in Script", t.muted)
        .single_line()
        .w_full()
        .h(30.0)
        .px(9.0)
        .radius(7.0)
        .fill(t.field)
        .pl(30.0)
        .child(
            icon(&icons::SEARCH, 14.0)
                .color(t.muted)
                .absolute(8.0, 8.0)
                .inert(),
        )
        .color(t.text)
        .on_edit_opt(|s: &mut Canvas| s.scripts.editor.as_mut().map(|e| &mut e.query))
        .on_input_key(Canvas::script_key);
    let code = CodeEditor::new(&e.source)
        .key("script-code")
        .label("JavaScript")
        .language("javascript")
        .height(
            (h - 274.0
                - if e.finding { 40.0 } else { 0.0 }
                - if e.message.is_empty() { 0.0 } else { 21.0 })
            .max(96.0)
                - if s.scripts.choice { 32.0 } else { 0.0 },
        )
        .indent_with_tab(false)
        .read_only(s.scripts.running() || s.scripts.choice || deleted)
        .markers(
            e.error
                .as_ref()
                .filter(|(line, _)| *line > 0)
                .map(|(line, message)| {
                    GutterMarker::new(
                        "script-error",
                        *line as usize - 1,
                        &crate::theme::icons::CLOSE,
                    )
                    .tone(MarkerTone::Danger)
                    .label(format!("Line {line}: {message}"))
                }),
        )
        .text_highlights(e.error.as_ref().filter(|(line, _)| *line > 0).map(|_| {
            let (a, b) = e.source.range();
            TextHighlight::new(a..b, t.danger.alpha(0.2)).key("script-error-range")
        }))
        .text_highlights({
            let (a, b) = e.source.range();
            (a != b && e.source.text.get(a..b) == Some(e.query.text.as_str()))
                .then(|| TextHighlight::new(a..b, t.accent.alpha(0.22)).key("script-match"))
        })
        .on_edit_opt(|s: &mut Canvas| s.scripts.editor.as_mut().map(|e| &mut e.source))
        .on_change(Canvas::save_script)
        .on_key(Canvas::script_key)
        .build(&ui::kit(t));
    let button = |key: &'static str, label: &'static str, act: fn(&mut Canvas, &mut Tx)| {
        ui::button(t, key, label)
            .px(9.0)
            .child(text(label).font(font(12.0, 550.0)).color(t.text))
            .on_press(act)
    };
    let heading = row()
        .key("script-heading")
        .w_full()
        .gap(8.0)
        .items_center()
        .child(name)
        .children(cfg!(target_os = "macos").then(|| {
            let (id, title) = if s.scripts.running() {
                ("script-stop", "Stop")
            } else {
                ("script-run", "Run")
            };
            ui::button(t, id, title)
                .px(9.0)
                .fill(t.accent)
                .hover(t.accent)
                .press(t.accent)
                .help(if s.scripts.running() {
                    "Stop Script"
                } else {
                    "Run Script (⌘R)"
                })
                .disabled(!s.available(id))
                .child(text(title).font(font(12.0, 550.0)).color(t.on_accent))
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.act(id, tx))
        }))
        .child(button("script-done", "Done", Canvas::close_script));
    let mut list = col()
        .w(150.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            row()
                .w_full()
                .h(28.0)
                .items_center()
                .child(
                    text("Scripts")
                        .font(font(12.0, 550.0))
                        .color(t.muted)
                        .grow(1.0),
                )
                .child(
                    ui::button(t, "script-add", "New Script")
                        .size(24.0, 24.0)
                        .disabled(s.scripts.running() || s.scripts.choice)
                        .child(text("+").font(font(18.0, 500.0)).color(t.text))
                        .on_press(Canvas::new_script),
                ),
        );
    for script in s.scripts.saved.iter().filter(|s| !s.deleted) {
        let id = script.id;
        let mut item = row()
            .key(format!("script-edit-{id}"))
            .role("button")
            .label(&script.name)
            .disabled(s.scripts.running())
            .focusable(true)
            .w_full()
            .h(30.0)
            .px(6.0)
            .radius(6.0)
            .items_center()
            .hover(t.hover)
            .press(t.press)
            .child(
                text(script.name.clone())
                    .font(font(12.0, 500.0))
                    .color(t.text)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.edit_script(id, tx))
            .on_secondary_press(move |s: &mut Canvas, _: PointerPress, tx: &mut Tx| {
                s.script_options(id, tx)
            })
            .child(
                ui::icon_button(
                    t,
                    &format!("script-options-{id}"),
                    "Script Options",
                    &icons::MORE,
                    false,
                )
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.script_options(id, tx)),
            );
        if id == e.id {
            item = item.fill(t.accent.alpha(0.15));
        }
        list = list.child(item);
    }
    if s.scripts.saved.iter().any(|s| s.deleted) {
        list = list.child(
            text("Recently Deleted")
                .font(font(12.0, 500.0))
                .color(t.muted)
                .mt(12.0),
        );
        for script in s.scripts.saved.iter().filter(|s| s.deleted) {
            let id = script.id;
            list = list.child(
                ui::button(
                    t,
                    &format!("script-recover-{id}"),
                    &format!("Recover {}", script.name),
                )
                .child(
                    text(script.name.clone())
                        .font(font(12.0, 400.0))
                        .color(t.muted)
                        .w_full()
                        .truncate(),
                )
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.script_action(id, "recover", tx)),
            );
        }
    }
    let body = row()
        .key("script-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(12.0)
        .child(list)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .children(e.finding.then_some(query))
                .child(code)
                .children(s.scripts.choice.then(|| {
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(button("script-keep", "Keep Changes", |s, tx| {
                            s.resolve_script(true, tx)
                        }))
                        .child(button("script-revert", "Undo Changes", |s, tx| {
                            s.resolve_script(false, tx)
                        }))
                }))
                .child(
                    col()
                        .key("script-output")
                        .role("region")
                        .label("Script Output")
                        .focusable(true)
                        .w_full()
                        .h(72.0)
                        .scroll(ScrollSpec { stick_bottom: true })
                        .child(
                            text(if e.output.is_empty() {
                                "Output appears here after you run the script."
                            } else {
                                &e.output
                            })
                            .font(font(12.0, 400.0).mono())
                            .color(t.text)
                            .wrap(),
                        ),
                )
                .children((!e.message.is_empty()).then(|| {
                    text(&e.message)
                        .role("status")
                        .font(font(12.0, 400.0))
                        .color(t.muted)
                        .wrap()
                })),
        );
    let width = w - 128.0;
    Some(
        ui::panel(t)
            .key("script-panel")
            .role("dialog")
            .label("Scripts")
            .absolute(64.0, 64.0)
            .size(width, h - 128.0)
            .modal_tx(true, Canvas::dismiss_script)
            .child(
                col()
                    .w_full()
                    .h_full()
                    .padding(12.0)
                    .gap(8.0)
                    .child(heading)
                    .children(s.script_name_error().map(|m| {
                        text(m)
                            .key("script-name-error")
                            .font(font(12.0, 400.0))
                            .color(t.danger)
                    }))
                    .child(body),
            ),
    )
}
