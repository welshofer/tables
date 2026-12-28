//! Scripts are documents in the library, with their own text-editing undo.

use super::{Canvas, names};
use crate::theme::{Theme, font};
use crate::ui;
use rune::{
    El, Key, KeyEvent, ScrollSpec, TextEdit, TextHighlight, Tx, col, row, text, text_input,
};
use rune_kit::CodeEditor;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Script {
    pub id: Uuid,
    pub name: String,
    pub source: String,
}

pub(super) struct Editor {
    pub id: Uuid,
    pub name: TextEdit,
    pub source: TextEdit,
    pub output: String,
    pub error: Option<(u32, String)>,
    query: TextEdit,
    pub(super) message: String,
}

#[derive(Default)]
pub(super) struct State {
    pub saved: Vec<Script>,
    pub editor: Option<Editor>,
    #[cfg(target_os = "macos")]
    pub run: Option<super::script_run::Run>,
    #[cfg(target_os = "macos")]
    pub calling: bool,
    #[cfg(target_os = "macos")]
    pub agent_run: bool,
    #[cfg(target_os = "macos")]
    pub last: Option<serde_json::Value>,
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
        self.commit_script_name(tx);
        let name = (1..)
            .map(|n| format!("Script {n}"))
            .find(|name| {
                !self
                    .scripts
                    .saved
                    .iter()
                    .any(|s| names::same(&s.name, name))
            })
            .unwrap();
        let script = Script {
            id: Uuid::new_v4(),
            name,
            source: "print(canvas.name);\n".into(),
        };
        let id = script.id;
        self.scripts.saved.push(script);
        self.changed();
        self.edit_script(id, tx);
    }

    pub(super) fn edit_script(&mut self, id: Uuid, tx: &mut Tx) {
        if self.scripts.running() {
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
        self.scripts.editor = Some(Editor {
            id,
            name: TextEdit::new(&script.name),
            source: TextEdit::new(&script.source),
            output: String::new(),
            error: None,
            query: TextEdit::new(""),
            message: "Write a script, then use Copy Script to see its Terminal command.".into(),
        });
        tx.focus_in("script-code", "input", false);
        tx.instant();
    }

    pub(super) fn script_name_error(&self) -> Option<&'static str> {
        let e = self.scripts.editor.as_ref()?;
        let name = e.name.text.trim();
        if name.is_empty() {
            return Some("Enter a name for the script.");
        }
        self.scripts
            .saved
            .iter()
            .any(|s| s.id != e.id && names::same(&s.name, name))
            .then_some("That script name is already in use. Choose another name.")
    }

    pub(super) fn save_script(&mut self, _tx: &mut Tx) {
        let Some(e) = &self.scripts.editor else {
            return;
        };
        let Some(script) = self.scripts.saved.iter_mut().find(|s| s.id == e.id) else {
            return;
        };
        script.source.clone_from(&e.source.text);
        self.changed();
    }

    pub(super) fn commit_script_name(&mut self, tx: &mut Tx) {
        if self.script_name_error().is_none()
            && let Some(e) = &self.scripts.editor
            && let Some(script) = self.scripts.saved.iter_mut().find(|s| s.id == e.id)
        {
            script.name = e.name.text.trim().into();
        }
        self.save_script(tx);
    }

    pub(super) fn close_script(&mut self, tx: &mut Tx) {
        #[cfg(target_os = "macos")]
        {
            let running = self.scripts.running();
            self.stop_script(tx);
            self.scripts.run = None;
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
        let (i, at) = self.project().active;
        tx.focus(format!("table-{i}-{at}"), true);
        tx.instant();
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
        if self.scripts.editor.is_none() {
            return false;
        }
        match ev.key {
            #[cfg(target_os = "macos")]
            Key::Escape if self.scripts.running() => self.stop_script(tx),
            Key::Command('s') => self.commit_script_name(tx),
            Key::Command('f') => tx.focus("script-find", true),
            Key::Enter if tx.focused() == Some("script-find") => self.find_script(tx),
            Key::Command('g') => self.find_script(tx),
            Key::Escape => self.close_script(tx),
            _ => return false,
        }
        true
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
    let name = text_input(&e.name, font(14.0, 550.0))
        .key("script-name")
        .label("Script Name")
        .single_line()
        .read_only(s.scripts.running())
        .grow(1.0)
        .min_w(0.0)
        .h(30.0)
        .color(t.text)
        .on_edit_opt(|s: &mut Canvas| s.scripts.editor.as_mut().map(|e| &mut e.name))
        .on_input_change(Canvas::save_script)
        .on_focus_lost(Canvas::commit_script_name)
        .on_input_key(Canvas::script_key);
    let query = text_input(&e.query, font(13.0, 400.0))
        .key("script-find")
        .label("Find in Script")
        .placeholder("Find in Script", t.muted)
        .single_line()
        .w_full()
        .h(28.0)
        .color(t.text)
        .on_edit_opt(|s: &mut Canvas| s.scripts.editor.as_mut().map(|e| &mut e.query))
        .on_input_key(Canvas::script_key);
    let code = CodeEditor::new(&e.source)
        .key("script-code")
        .label("JavaScript")
        .language("javascript")
        .height((h - 220.0).clamp(96.0, 390.0))
        .indent_with_tab(false)
        .read_only(s.scripts.running())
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
        .child(button("script-copy", "Copy Script", Canvas::copy_script))
        .child(button("script-done", "Done", Canvas::close_script));
    let mut list = col().w(140.0).min_h(0.0).scroll(ScrollSpec {
        stick_bottom: false,
    });
    for script in &s.scripts.saved {
        let id = script.id;
        list = list.child(
            ui::button(t, &format!("script-edit-{id}"), &script.name)
                .disabled(s.scripts.running())
                .w_full()
                .child(
                    text(script.name.clone())
                        .font(font(12.0, 500.0))
                        .color(t.text)
                        .truncate(),
                )
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.edit_script(id, tx)),
        );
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
                .child(query)
                .child(code)
                .child(
                    text(&e.message)
                        .role("status")
                        .font(font(12.0, 400.0))
                        .color(t.muted)
                        .wrap(),
                ),
        );
    let width = (w - 48.0).min(900.0);
    Some(
        ui::panel(t)
            .key("script-panel")
            .role("dialog")
            .label("Scripts")
            .absolute((w - width) / 2.0, 40.0)
            .size(width, (h - 80.0).min(620.0))
            .modal_tx(true, Canvas::close_script)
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
