//! A template is a portable canvas. Its name and deletion state are on the file so the
//! chooser can list or rename it without decoding (or rewriting) its images.

use super::{Canvas, Panel, Project, close, key, names, review::Review, unique};
use crate::canvas::{images, panel_controls::button, persistence, persistence::document};
use crate::theme::{Theme, font};
use crate::ui;
use rune::{Align, El, LiveRegion, ScrollSpec, TextEdit, Tx, col, row, text, text_input};
use rune_kit::ScrollBar;
use std::path::{Path, PathBuf};
use std::{fs, io};
use uuid::Uuid;

const READ: &str = "Couldn’t read My Templates. Check the templates folder beside your library.";
const WRITE: &str = "Couldn’t save the template. Check available space and try again.";
const CHANGE: &str = "Couldn’t change this template. Reopen My Templates and try again.";

pub(super) enum Page {
    BuiltIn,
    List(bool),
    Save(Box<Review>),
    Rename(usize),
    Purge(usize),
}

struct Kept {
    id: Uuid,
    name: String,
    deleted: bool,
    // Scripted previews have no library and must never reach the real one.
    memory: Vec<u8>,
}

#[derive(Default)]
pub(in crate::canvas) struct Shelf {
    pub(in crate::canvas) folder: Option<PathBuf>,
    list: Vec<Kept>,
}

fn path(dir: &Path, id: Uuid, name: &str, deleted: bool) -> PathBuf {
    let ext = if deleted { "deleted" } else { "tablescanvas" };
    dir.join(format!("{id} {name}.{ext}"))
}

fn files(dir: &Path) -> io::Result<Vec<Kept>> {
    let mut list = vec![];
    if !dir.try_exists()? {
        return Ok(list);
    }
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file = entry.path();
        let deleted = match file.extension().and_then(|e| e.to_str()) {
            Some("tablescanvas") => false,
            Some("deleted") => true,
            _ => continue,
        };
        let Some((id, name)) = file.file_stem().and_then(|s| s.to_str()?.split_once(' ')) else {
            continue;
        };
        if let Ok(id) = id.parse()
            && entry.file_type()?.is_file()
            && path(dir, id, name, deleted) == file
        {
            list.push(Kept {
                id,
                name: name.into(),
                deleted,
                memory: vec![],
            });
        }
    }
    list.sort_by_cached_key(|f| f.name.to_lowercase());
    Ok(list)
}

impl Shelf {
    fn load(&mut self) -> io::Result<()> {
        if let Some(folder) = &self.folder {
            self.list = files(folder)?;
        }
        Ok(())
    }

    fn taken(&self, name: &str, except: Option<usize>) -> bool {
        let mut active = self.list.iter().enumerate().filter(|(_, f)| !f.deleted);
        active.any(|(i, f)| except != Some(i) && names::same(&f.name, name))
    }

    fn add(&mut self, name: String, bytes: Vec<u8>) -> Result<(), &'static str> {
        let id = Uuid::new_v4();
        let memory = if let Some(dir) = &self.folder {
            if !dir.try_exists().map_err(|_| WRITE)? {
                fs::create_dir(dir).map_err(|_| WRITE)?;
            }
            if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                return Err(WRITE);
            }
            persistence::write_over(&path(dir, id, &name, false), &bytes, || Ok(()))
                .map_err(|_| WRITE)?;
            vec![]
        } else {
            bytes
        };
        self.list.push(Kept {
            id,
            name,
            deleted: false,
            memory,
        });
        Ok(())
    }

    fn open(&self, i: usize, store: &images::Store) -> Result<Project, &'static str> {
        let f = &self.list[i];
        let bytes;
        let content = if let Some(dir) = &self.folder {
            let file = path(dir, f.id, &f.name, false);
            if !dir.symlink_metadata().is_ok_and(|m| m.is_dir())
                || !file.symlink_metadata().is_ok_and(|m| m.is_file())
            {
                return Err(READ);
            }
            bytes = Canvas::workbook_bytes(&file, true)?;
            &bytes
        } else {
            &f.memory
        };
        let (mut project, missing) = document::read_with(content, store)?;
        if missing > 0 {
            return Err("This template is missing an image. No canvas was created.");
        }
        project.name.clone_from(&f.name);
        Ok(project)
    }

    fn change(&mut self, i: usize, to: Option<(String, bool)>) -> io::Result<()> {
        let f = &mut self.list[i];
        if let Some(dir) = &self.folder {
            let from = path(dir, f.id, &f.name, f.deleted);
            if !dir.symlink_metadata()?.is_dir() || !from.symlink_metadata()?.is_file() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            if let Some((name, deleted)) = &to {
                let dest = path(dir, f.id, name, *deleted);
                let moved = f.deleted != *deleted || !names::same(&f.name, name);
                if moved && dest.try_exists()? {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                fs::rename(from, dest)?;
            } else {
                fs::remove_file(from)?;
            }
        }
        if let Some(next) = to {
            (f.name, f.deleted) = next;
        } else {
            self.list.remove(i);
        }
        Ok(())
    }
}

impl Canvas {
    fn template_error(&mut self, why: &'static str, tx: &mut Tx) {
        self.templates.as_mut().unwrap().error = Some(why);
        tx.announce(why, LiveRegion::Assertive);
        tx.instant();
    }

    pub(super) fn my_templates(&mut self, tx: &mut Tx) {
        if self.personal.load().is_err() {
            close(self, tx);
            return self.refuse(READ, tx);
        }
        self.list_templates(false, tx);
    }

    fn list_templates(&mut self, deleted: bool, tx: &mut Tx) {
        let panel = self.templates.as_mut().unwrap();
        panel.page = Page::List(deleted);
        panel.error = None;
        let first = self.personal.list.iter().position(|f| !f.deleted);
        match first.filter(|_| !deleted) {
            Some(i) => tx.focus(format!("template-use-{i}"), true),
            None => tx.focus("templates-back", true),
        }
        tx.instant();
    }

    pub(in crate::canvas) fn save_template(&mut self, tx: &mut Tx) {
        if self.personal.load().is_err() {
            return self.refuse(READ, tx);
        }
        let name = unique(&self.project().name, |n| self.personal.taken(n, None));
        let review = Review::new(self.project());
        self.show_templates(tx);
        let panel = self.templates.as_mut().unwrap();
        panel.page = Page::Save(Box::new(review));
        panel.name = TextEdit::new(name);
        tx.focus("template-name", true);
    }

    fn confirm_template(&mut self, tx: &mut Tx) {
        let Some(panel) = &mut self.templates else {
            return;
        };
        let name = panel.name.text.trim().to_owned();
        let rename = match panel.page {
            Page::Purge(i) => {
                if self.personal.change(i, None).is_err() {
                    return self.template_error(CHANGE, tx);
                }
                return self.list_templates(true, tx);
            }
            Page::Rename(i) => Some(i),
            Page::Save(_) => None,
            _ => return,
        };
        let invalid = name.contains(['/', '\\', ':']) || name.chars().any(char::is_control);
        if invalid || name.is_empty() || name.len() > 180 {
            return self.template_error("Enter a short name without /, \\ or :.", tx);
        }
        if self.personal.taken(&name, rename) {
            return self.template_error("A template already has this name. Choose another.", tx);
        }
        if let Some(i) = rename {
            if self.personal.change(i, Some((name, false))).is_err() {
                return self.template_error(CHANGE, tx);
            }
            self.list_templates(false, tx);
        } else if let Page::Save(review) = &mut panel.page {
            let bytes = review.write(&self.images);
            if let Err(why) = bytes.and_then(|b| self.personal.add(name.clone(), b)) {
                return self.template_error(why, tx);
            }
            close(self, tx);
            self.say(format!("Saved “{name}” in My Templates."), tx);
        }
    }

    fn move_template(&mut self, i: usize, tx: &mut Tx) {
        let f = &self.personal.list[i];
        let deleted = f.deleted;
        let name = unique(&f.name, |n| self.personal.taken(n, Some(i)));
        if self.personal.change(i, Some((name, !deleted))).is_err() {
            return self.template_error(CHANGE, tx);
        }
        self.list_templates(deleted, tx);
        let message = match deleted {
            true => "Recovered in My Templates.",
            false => "Moved to Recently Deleted.",
        };
        tx.announce(message, LiveRegion::Polite);
    }
}

fn list(s: &Canvas, t: &Theme, deleted: bool, h: f32) -> El {
    let files = s.personal.list.iter().enumerate();
    let files = files.filter(|(_, f)| f.deleted == deleted);
    let count = files.clone().count();
    if count == 0 {
        let hint = match deleted {
            true => "No deleted templates.",
            false => "Choose File → Save as Template… to keep a starting point from a canvas.",
        };
        return text(hint).font(font(13.0, 400.0)).color(t.muted).wrap();
    }
    let mut rows = col()
        .key("templates-list")
        .w_full()
        .h((count.min(7) as f32 * 40.0).min(h - 160.0))
        .gap(4.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    for (i, file) in files {
        let action = |id: &str, label: &str| {
            button(t, &format!("template-{id}-{i}"), label, false)
                .label(format!("{label} {}", file.name))
        };
        let name = text(&file.name)
            .font(font(13.0, 550.0))
            .color(t.text)
            .min_w(0.0)
            .grow(1.0)
            .truncate()
            .help(&file.name);
        let line = row().w_full().items_center().gap(6.0).h(36.0).child(name);
        let edit = move |s: &mut Canvas, tx: &mut Tx| {
            let p = s.templates.as_mut().unwrap();
            p.name = TextEdit::new(&s.personal.list[i].name);
            p.error = None;
            let (page, focus) = match deleted {
                true => (Page::Purge(i), "templates-cancel"),
                false => (Page::Rename(i), "template-name"),
            };
            p.page = page;
            tx.focus(focus, true);
            tx.instant();
        };
        let move_one = move |s: &mut Canvas, tx: &mut Tx| s.move_template(i, tx);
        rows = rows.child(if deleted {
            line.child(action("recover", "Recover").on_press(move_one))
                .child(action("purge", "Delete Permanently…").on_press(edit))
        } else {
            line.child(action("rename", "Rename…").on_press(edit))
                .child(action("delete", "Delete").on_press(move_one))
                .child(
                    action("use", "Use").on_press(move |s: &mut Canvas, tx: &mut Tx| {
                        match s.personal.open(i, &s.images) {
                            Ok(p) => s.start_copy(p, tx),
                            Err(why) => s.template_error(why, tx),
                        }
                    }),
                )
        });
    }
    rows.scroll_bar(&ui::kit(t))
}

pub(super) fn body(s: &Canvas, p: &Panel, t: &Theme, h: f32) -> Option<(&'static str, El)> {
    let (title, action) = match p.page {
        Page::BuiltIn => return None,
        Page::List(false) => ("My Templates", "Recently Deleted"),
        Page::List(true) => ("Recently Deleted", "My Templates"),
        Page::Save(_) => ("Save as Template", "Save Template"),
        Page::Rename(_) => ("Rename Template", "Rename"),
        Page::Purge(_) => ("Delete Template Permanently?", "Delete Permanently"),
    };
    let mut body = col()
        .w_full()
        .gap(10.0)
        .child(text(title).font(font(16.0, 600.0)).color(t.text));
    let mut actions = row().w_full().gap(8.0).items_center().justify_end();
    match &p.page {
        Page::List(deleted) => {
            let next = !deleted;
            body = body.child(list(s, t, *deleted, h));
            let back = button(t, "templates-back", "Built-in Templates", false);
            let toggle = button(t, "templates-deleted", action, false);
            actions = actions
                .child(back.on_press(|s: &mut Canvas, tx: &mut Tx| {
                    s.templates.as_mut().unwrap().page = Page::BuiltIn;
                    tx.focus("template-0", true);
                    tx.instant();
                }))
                .child(
                    toggle.on_press(move |s: &mut Canvas, tx: &mut Tx| s.list_templates(next, tx)),
                )
                .child(rune::el().grow(1.0));
        }
        Page::Purge(i) => {
            let note = format!(
                "“{}” can’t be recovered. Canvases made from it won’t change.",
                s.personal.list[*i].name
            );
            let warning = text(note).font(font(13.0, 400.0)).color(t.text);
            body = body.child(warning.wrap_anywhere());
        }
        _ => {
            let name = text_input(&p.name, font(13.0, 400.0))
                .key("template-name")
                .label("Template name")
                .placeholder("Template name", t.muted)
                .single_line()
                .select_all_on_focus(true)
                .align_y(Align::Center)
                .w_full()
                .h(30.0)
                .px(8.0)
                .radius(6.0)
                .fill(t.field)
                .color(t.text)
                .on_edit_opt(|s: &mut Canvas| Some(&mut s.templates.as_mut()?.name))
                .on_input_key(key)
                .on_submit(Canvas::confirm_template);
            body = body.child(name);
            if let Page::Save(review) = &p.page {
                body = body.h(500.0_f32.min(h - 60.0)).child(review.view(t));
            }
        }
    }
    actions = actions.child(button(t, "templates-cancel", "Cancel", false).on_press(close));
    if !matches!(p.page, Page::List(_)) {
        let primary = !matches!(p.page, Page::Purge(_));
        let confirm = button(t, "template-confirm", action, primary);
        actions = actions.child(confirm.on_press(Canvas::confirm_template));
    }
    let error = p.error.map(|e| {
        let warning = text(e).font(font(13.0, 500.0)).color(t.danger);
        warning.role("alert").label(e).wrap()
    });
    Some((title, body.children(error).child(actions)))
}
