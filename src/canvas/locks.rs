use super::{Canvas, Project};
use crate::theme::{Theme, font};
use rune::{El, Icon, LiveRegion, PopupItem, PopupMenu, Tx, col, text};

pub(super) const LOCKED: &str = "This object is locked. Choose Arrange → Unlock to change it.";
pub(super) static ICON: Icon = Icon::svg(
    "object-lock",
    r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5"><rect x="4" y="9" width="12" height="9" rx="2"/><path d="M6.5 9V6a3.5 3.5 0 0 1 7 0v3M10 12v3"/></svg>"#,
);

fn reading(id: &str) -> bool {
    matches!(
        id,
        "new"
            | "new-template"
            | "save-template"
            | "open"
            | "print"
            | "settings"
            | "agents"
            | "shortcuts"
            | "notices"
            | "spelling"
            | "spelling-next"
            | "show-references"
            | "show-formulas"
            | "next-error"
            | "previous-error"
            | "add-plot"
            | "share"
            | "duplicate-canvas"
            | "rename-canvas"
            | "import"
            | "autocomplete"
            | "find"
            | "google"
            | "lock"
            | "unlock"
            | "undo"
            | "redo"
            | "copy"
            | "copy-style"
            | "copy-selection-csv"
            | "paste"
            | "duplicate"
            | "add-table"
            | "table-from-selection"
            | "add-pivot"
            | "add-text"
            | "add-image"
            | "quick"
            | "sidebar"
            | "inspector"
            | "focus-inspector"
            | "function"
            | "help"
            | "scripting-guide"
            | "fit"
            | "export"
            | "export-excel"
            | "export-excel-notes"
            | "export-canvas"
            | "export-pdf"
            | "find-next"
            | "find-notes"
            | "find-previous"
            | "find-replace"
            | "open-link"
            | "copy-link"
            | "delete-project-forever"
            | "recover-project"
    ) || id.starts_with("zoom-")
        || id.starts_with("add-chart")
        || id.starts_with("shape-")
        || id.starts_with("google-")
        || id.starts_with("copy-stat-")
        || id.starts_with("heatmap-")
        || id.starts_with("jump-")
        || id.starts_with("script-")
        || id.starts_with("script:")
}

pub(super) fn menu(s: &Canvas, menu: PopupMenu) -> PopupMenu {
    menu.separator()
        .item(PopupItem::new("lock", "Lock").enabled(s.available("lock")))
        .item(PopupItem::new("unlock", "Unlock").enabled(s.available("unlock")))
}

pub(super) fn controls(t: &Theme) -> El {
    col()
        .key("locked-object")
        .w_full()
        .gap(12.0)
        .child(
            text(LOCKED)
                .w_full()
                .wrap()
                .font(font(13.0, 400.0))
                .color(t.muted),
        )
        .child(
            crate::ui::button(t, "unlock-object", "Unlock")
                .h(30.0)
                .center()
                .child(text("Unlock").font(font(13.0, 500.0)).color(t.accent))
                .on_press(|s: &mut Canvas, tx: &mut Tx| s.act("unlock", tx)),
        )
}

impl Project {
    pub(super) fn locked_selection(&self) -> bool {
        if !self.mixed.is_empty() {
            return self
                .object_selection()
                .iter()
                .any(|&l| self.object_locked(l));
        }
        if let Some(i) = self.chart {
            return self.charts[i].locked;
        }
        if self.selected.is_empty() {
            return self.tables[self.active.0].locked;
        }
        self.selected.iter().any(|&i| self.tables[i].locked)
    }

    pub(super) fn has_locks(&self) -> bool {
        self.tables.iter().any(|t| t.locked) || self.charts.iter().any(|c| c.locked)
    }
}

impl Canvas {
    pub(super) fn locked_command(&self, id: &str) -> bool {
        let p = self.project();
        if matches!(id, "gather" | "reset" | "delete-canvas") {
            return p.has_locks();
        }
        !reading(id) && p.locked_selection()
    }

    pub(super) fn refuse_locked(&mut self, locked: bool, tx: &mut Tx) -> bool {
        if locked {
            self.notice = Some(LOCKED);
            tx.announce(LOCKED, LiveRegion::Assertive);
            tx.instant();
        }
        locked
    }

    pub(super) fn can_lock(&self, lock: bool) -> bool {
        let p = self.project();
        if let Some(i) = p.chart {
            return p.charts[i].locked != lock;
        }
        let tables = if p.selected.is_empty() {
            std::slice::from_ref(&p.active.0)
        } else {
            &p.selected
        };
        tables.iter().any(|&i| p.tables[i].locked != lock)
    }

    pub(super) fn lock(&mut self, lock: bool, tx: &mut Tx) {
        if lock && self.project().chart.is_some() && self.chart_data.is_some() {
            self.apply_chart(tx);
            self.record();
        }
        let p = self.project_mut();
        if let Some(i) = p.chart {
            p.charts[i].locked = lock;
        } else {
            let tables = if p.selected.is_empty() {
                vec![p.active.0]
            } else {
                p.selected.clone()
            };
            for i in tables {
                p.tables[i].locked = lock;
            }
        }
        self.changed();
        tx.announce(
            if lock { "Locked." } else { "Unlocked." },
            LiveRegion::Polite,
        );
        tx.blur();
        tx.instant();
    }
}
