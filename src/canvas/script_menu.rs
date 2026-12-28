//! Saved scripts share one target and one availability rule in menus and Quick Actions.

use super::Canvas;
use crate::quick::Action;
use rune::{Key, KeyEvent, LiveRegion, MenuItem, PopupItem, PopupMenu, Tx};
use uuid::Uuid;

impl Canvas {
    pub(super) fn script_target(&self, action: &str) -> Option<Uuid> {
        let mut parts = action.strip_prefix("script:")?.split(':');
        let canvas: Uuid = parts.next()?.parse().ok()?;
        let id: Uuid = parts.next()?.parse().ok()?;
        (parts.next().is_none()
            && canvas == self.project().id
            && self.scripts.saved.iter().any(|s| s.id == id && !s.deleted))
        .then_some(id)
    }

    pub(super) fn script_actions(&self) -> Vec<(Action, bool)> {
        self.scripts
            .saved
            .iter()
            .filter(|s| !s.deleted)
            .map(|s| {
                let id = format!("script:{}:{}", self.project().id, s.id);
                let enabled = self.available(&id);
                (
                    Action {
                        id: id.into(),
                        title: format!("Run {}", s.name).into(),
                        keys: if s.shortcut == 0 {
                            String::new()
                        } else {
                            format!("⌃⌘{}", s.shortcut)
                        },
                        menu: "Scripts",
                    },
                    enabled,
                )
            })
            .collect()
    }

    pub(super) fn script_shortcut(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !ev.mods.cmd || !ev.mods.ctrl || ev.mods.alt || ev.mods.shift || tx.text_focused() {
            return false;
        }
        let Key::Command(c @ '1'..='9') = ev.key else {
            return false;
        };
        let slot = c as u8 - b'0';
        let Some(s) = self
            .scripts
            .saved
            .iter()
            .find(|s| !s.deleted && s.shortcut == slot)
        else {
            return false;
        };
        let action = format!("script:{}:{}", self.project().id, s.id);
        self.act(&action, tx);
        true
    }

    pub(super) fn set_script_shortcut(&mut self, id: Uuid, slot: u8, tx: &mut Tx) {
        if self.scripts.running() || self.scripts.choice || slot > 9 {
            return;
        }
        if slot != 0
            && self
                .scripts
                .saved
                .iter()
                .any(|s| s.id != id && !s.deleted && s.shortcut == slot)
        {
            let message = "That shortcut belongs to another script. Choose a different one.";
            if let Some(e) = &mut self.scripts.editor {
                e.message = message.into();
            }
            tx.announce(message, LiveRegion::Polite);
            return;
        }
        if let Some(s) = self
            .scripts
            .saved
            .iter_mut()
            .find(|s| s.id == id && !s.deleted)
        {
            s.shortcut = slot;
            self.changed();
            tx.instant();
        }
    }

    pub(super) fn script_shortcuts(&self, id: Uuid) -> PopupMenu {
        (0..=9).fold(PopupMenu::new(), |menu, slot| {
            let name = if slot == 0 {
                "None".into()
            } else {
                format!("Control-Command-{slot}")
            };
            let chosen = self
                .scripts
                .saved
                .iter()
                .any(|s| s.id == id && s.shortcut == slot);
            let used = slot != 0
                && self
                    .scripts
                    .saved
                    .iter()
                    .any(|s| s.id != id && !s.deleted && s.shortcut == slot);
            menu.item(
                PopupItem::new(format!("shortcut:{slot}"), name)
                    .checked(chosen)
                    .enabled(!used),
            )
        })
    }
}

pub(super) fn items(scripts: Vec<(Action, bool)>) -> Vec<MenuItem<Canvas>> {
    scripts
        .into_iter()
        .map(|(action, enabled)| {
            let id = action.id.to_string();
            let run = id.clone();
            let title = action
                .title
                .strip_prefix("Run ")
                .unwrap_or(&action.title)
                .to_owned();
            let mut item = MenuItem::with_action(title, move |s: &mut Canvas, tx| s.act(&run, tx))
                .id(id)
                .menu("Scripts")
                .enabled(enabled);
            if let Some(slot) = action.keys.strip_prefix("⌃⌘") {
                item = item
                    .key_equivalent(format!("ctrl+cmd+{slot}").parse().unwrap())
                    .keys_first();
            }
            item
        })
        .collect()
}
