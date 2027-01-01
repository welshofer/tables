//! Save a local copy to share, without changing access or contacting a service.

use super::Canvas;
use crate::theme::{Theme, font};
use rune::{Cursor, El, Icon, PopupItem, PopupMenu, Tx, icon, row, text};

static SHARE: Icon = Icon::svg(
    "share-copy",
    r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M10 12V2m-3 3 3-3 3 3M6 8H4a1 1 0 0 0-1 1v8a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V9a1 1 0 0 0-1-1h-2"/></svg>"#,
);
const FINISH: &str = "Finish editing chart data with Done or Cancel before sharing a copy.";

pub(super) fn button(s: &Canvas, t: &Theme, compact: bool) -> El {
    let mut button = row()
        .key("share")
        .role("button")
        .label("Share a Copy")
        .help(s.command_tip("share"))
        .focusable(true)
        .tab_always(true)
        .press_on_return()
        .preserve_focus_on_press(true)
        .h(30.0)
        .px(7.0)
        .gap(5.0)
        .items_center()
        .radius(7.0)
        .hover(t.hover)
        .press(t.press)
        .cursor(Cursor::Pointer)
        .child(icon(&SHARE, 19.0).color(t.text))
        .on_press(|s: &mut Canvas, tx: &mut Tx| s.act("share", tx));
    if !compact {
        button = button.child(text("Share").font(font(13.0, 500.0)).color(t.text));
    }
    button
}

impl Canvas {
    fn shares_hidden_data(&self) -> bool {
        let p = self.project();
        // An uncommitted edit can change a filter, even on another table.
        let dynamic = p
            .tables
            .iter()
            .any(|t| t.filter.is_some() || t.categorized());
        super::xlsx::includes_hidden(p)
            || dynamic
                && self
                    .export_draft()
                    .as_ref()
                    .is_some_and(super::xlsx::includes_hidden)
    }

    pub(super) fn share_copy(&mut self, tx: &mut Tx) {
        if self.renaming.is_some() {
            self.refuse(
                "Finish renaming with Return or Escape before sharing a copy.",
                tx,
            );
            return;
        }
        if self.command_blocked() || self.pressing || self.panning {
            return;
        }
        if self.chart_data.is_some() {
            self.refuse(FINISH, tx);
            return;
        }
        let p = self.project();
        let canvas = p.id;
        let table = p.tables[p.selected.first().copied().unwrap_or(p.active.0)].id;
        let focus = tx.focused().map(str::to_owned);
        let hidden = self.shares_hidden_data();
        let excel = if hidden {
            "Excel Workbook (Includes Hidden Data)…"
        } else if p.charts.is_empty() {
            "Excel Workbook (Tables Only)…"
        } else {
            "Excel Workbook…"
        };
        let mut menu = PopupMenu::new()
            .item(
                PopupItem::new("export-canvas", "Editable Canvas Copy…")
                    .enabled(self.available("export-canvas")),
            )
            .item(PopupItem::new("export-excel", excel).enabled(self.available("export-excel")));
        #[cfg(target_os = "macos")]
        {
            menu = menu.item(
                PopupItem::new("export-pdf", "PDF Copy (Includes Charts)…")
                    .enabled(self.available("export-pdf")),
            );
        }
        menu = menu
            .separator()
            .item(PopupItem::new("export", "Table as CSV…").enabled(self.available("export")));
        tx.popup_menu(menu, "share", move |s: &mut Canvas, id, tx| {
            let Some(id) = id else {
                if let Some(place) = s.editing {
                    tx.focus(place.key(), true);
                } else if let Some(key) = &focus {
                    tx.focus(key, false);
                } else {
                    s.go_on_typing(tx);
                }
                return;
            };
            let p = s.project();
            if p.id != canvas
                || id == "export-excel" && !hidden && s.shares_hidden_data()
                || id == "export"
                    && (p.tables[p.selected.first().copied().unwrap_or(p.active.0)].id != table
                        || !s.available(id))
            {
                s.refuse("The canvas or table changed. Open Share again.", tx);
                return;
            }
            if s.chart_data.is_some() {
                s.refuse(FINISH, tx);
                return;
            }
            s.act(id, tx);
        });
    }
}
