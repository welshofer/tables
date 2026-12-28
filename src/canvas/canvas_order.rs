use super::{Canvas, sidebar};
use rune::{LiveRegion, PopupAnchor, PopupItem, PopupMenu, Tx};
use uuid::Uuid;

pub(super) struct Dragged(pub(super) Uuid);

impl Canvas {
    pub(super) fn canvas_neighbors(&self, id: Uuid) -> [Option<Uuid>; 2] {
        let visible = sidebar::visible_canvases(self);
        let Some(i) = visible.iter().position(|p| *p == id) else {
            return [None; 2];
        };
        [
            i.checked_sub(1).map(|i| visible[i]),
            visible.get(i + 1).copied(),
        ]
    }

    pub(super) fn move_canvas(&mut self, id: Uuid, target: Uuid, before: bool, tx: &mut Tx) {
        if self.pressing || self.panning || self.command_blocked() {
            return;
        }
        let find = |id| self.projects.iter().position(|p| p.id == id);
        let Some((from, to)) = find(id).zip(find(target)) else {
            self.notice = Some("That canvas isn’t there any more.");
            tx.announce(self.notice.unwrap(), LiveRegion::Assertive);
            return;
        };
        let to = to + usize::from(!before);
        let to = to - usize::from(from < to);
        if from == to {
            return;
        }
        self.record();
        let current = self.project().id;
        let project = self.projects.remove(from);
        let name = project.name.clone();
        self.projects.insert(to, project);
        self.current = self.projects.iter().position(|p| p.id == current).unwrap();
        self.sidebar_hold = None;
        self.changed();
        self.record();
        self.say(format!("Moved “{name}” in the canvas list."), tx);
        self.restore_canvas_focus(id, tx);
        tx.instant();
    }

    pub(super) fn restore_canvas_focus(&self, id: Uuid, tx: &mut Tx) {
        if self.is_typing() && tx.text_focused() {
            return;
        }
        if let Some(place) = self.editing {
            tx.focus(place.key(), false);
        } else if !self.go_on_typing(tx) {
            tx.focus(format!("canvas-open-{id}"), false);
        }
    }

    pub(super) fn canvas_menu(&mut self, id: Uuid, at: impl Into<PopupAnchor>, tx: &mut Tx) {
        if self.pressing || self.panning || self.command_blocked() {
            return;
        }
        let Some(i) = self.projects.iter().position(|p| p.id == id) else {
            return;
        };
        let [up, down] = self.canvas_neighbors(id);
        let mut menu = PopupMenu::new()
            .item(PopupItem::new("move-up", "Move Up").enabled(up.is_some()))
            .item(PopupItem::new("move-down", "Move Down").enabled(down.is_some()))
            .separator();
        if self.projects[i].google.is_some() {
            menu = menu
                .item(PopupItem::new("google-update", "Update from Google Sheets"))
                .item(PopupItem::new(
                    "google-compare",
                    "Compare with Google Sheets…",
                ))
                .item(PopupItem::new("google-visit", "Open in Google Sheets"))
                .separator();
        }
        let menu = menu
            .item(PopupItem::new("duplicate", "Duplicate"))
            .separator()
            .item(PopupItem::new("delete", "Delete").destructive(true));
        tx.popup_menu(menu, at, move |s: &mut Canvas, picked, tx| {
            let Some(picked) = picked else { return };
            if let Some(target) = match picked {
                "move-up" => up,
                "move-down" => down,
                _ => None,
            } {
                return s.move_canvas(id, target, picked == "move-up", tx);
            }
            if let Some(i) = s.projects.iter().position(|p| p.id == id) {
                sidebar::project_pick(s, i, Some(picked), tx);
            } else {
                s.notice = Some("That canvas isn’t there any more.");
                tx.announce(s.notice.unwrap(), LiveRegion::Assertive);
            }
        });
    }
}
