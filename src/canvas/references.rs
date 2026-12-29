//! The selected cell's direct formula connections, prepared only when requested.

use super::{Canvas, Project, names};
use crate::engine::{Pos, Rect};
use crate::theme::{Theme, font};
use rune::{El, Tx, col, text};
use std::{cell::RefCell, rc::Rc};
use uuid::Uuid;

type Key = (Uuid, u64, usize, Pos);

#[derive(Clone)]
pub(super) struct Link {
    table: Uuid,
    pub(super) range: Rect,
    pub(super) label: String,
}

impl Link {
    pub(super) fn cell(table: Uuid, at: Pos) -> Self {
        Self {
            table,
            range: Rect::cell(at),
            label: at.to_string(),
        }
    }
}

#[derive(Default)]
pub(super) struct Connections {
    pub(super) reads: Vec<Link>,
    pub(super) users: Vec<Link>,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) enabled: bool,
    cache: RefCell<Option<(Key, Rc<Connections>)>>,
    #[cfg(test)]
    pub(super) builds: std::cell::Cell<usize>,
}

impl State {
    pub(super) fn connections(&self, p: &Project) -> Rc<Connections> {
        let (owner, at) = (p.active.0, p.cell());
        let key = (p.id, p.results.generation, owner, at);
        let mut cache = self.cache.borrow_mut();
        if let Some((known, links)) = &*cache
            && *known == key
        {
            return links.clone();
        }
        #[cfg(test)]
        self.builds.set(self.builds.get() + 1);
        let link = |i: usize, range| Link {
            table: p.tables[i].id,
            range,
            label: if i == owner {
                format!("{range}")
            } else {
                format!("{}{range}", names::qualifier(&p.tables[i].name))
            },
        };
        let mut connections = Connections::default();
        if let Some(cell) = p.tables[owner].sheet.cell(at).filter(|c| c.is_formula()) {
            for r in names::references(&cell.input) {
                if let Some((i, range)) = r.target(&p.tables, owner)
                    && !connections
                        .reads
                        .iter()
                        .any(|l| l.table == p.tables[i].id && l.range == range)
                {
                    connections.reads.push(link(i, range));
                }
            }
        }
        for (i, table) in p.tables.iter().enumerate() {
            for (&cell_at, cell) in table.sheet.cells() {
                if cell.is_formula()
                    && names::references(&cell.input).iter().any(|r| {
                        r.target(&p.tables, i)
                            .is_some_and(|(j, range)| j == owner && range.contains(at))
                    })
                {
                    connections.users.push(link(i, Rect::cell(cell_at)));
                }
            }
        }
        let connections = Rc::new(connections);
        *cache = Some((key, connections.clone()));
        connections
    }

    pub(super) fn users(&self, p: &Project, i: usize) -> Vec<Rect> {
        if !self.enabled || !p.cells_selected() || !p.active_visible() {
            return vec![];
        }
        self.connections(p)
            .users
            .iter()
            .filter(|l| l.table == p.tables[i].id)
            .map(|l| l.range)
            .collect()
    }
}

impl Canvas {
    pub(super) fn visit_connection(
        &mut self,
        canvas: Uuid,
        owner: (Uuid, Pos),
        link: &Link,
        tx: &mut Tx,
    ) {
        if self.command_blocked() || self.is_typing() || self.link_draft {
            return;
        }
        let p = self.project();
        if (p.id, p.tables[p.active.0].id, p.cell()) != (canvas, owner.0, owner.1) {
            self.refuse("The selection changed. Choose the reference again.", tx);
            return;
        }
        let Some(i) = p.tables.iter().position(|t| t.id == link.table) else {
            self.refuse("That table is no longer on this canvas.", tx);
            return;
        };
        let t = &p.tables[i];
        let range = link.range;
        let visible = || range.iter().filter(|&at| t.in_grid(at));
        let Some(at) = visible()
            .next()
            .filter(|_| range.max.col < t.cols && range.max.row < t.rows)
        else {
            self.refuse(
                "That reference isn’t visible. Show its rows and columns first.",
                tx,
            );
            return;
        };
        let last = visible().last().unwrap_or(at);
        self.deselect_chart(tx);
        self.raise(i);
        let p = self.project_mut();
        p.selected.clear();
        p.active = (i, at);
        p.far = (at != last).then_some(last);
        p.keep_heading(false);
        p.leave_overview();
        self.reveal_cell(i, at);
        tx.blur();
        tx.instant();
    }
}

pub(super) fn panel(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let links = s.references.connections(p);
    let owner = (p.tables[p.active.0].id, p.cell());
    let canvas = p.id;
    let heading = |label: String| {
        text(label)
            .role("heading")
            .font(font(12.0, 550.0))
            .color(t.muted)
    };
    let mut panel = col()
        .w_full()
        .gap(6.0)
        .child(heading(if links.reads.is_empty() {
            "Reads no cells".into()
        } else {
            format!(
                "Reads {}",
                links
                    .reads
                    .iter()
                    .map(|l| l.label.as_str())
                    .collect::<Vec<_>>()
                    .join(" and ")
            )
        }))
        .child(heading(format!(
            "Used by {}",
            super::count(links.users.len(), "formula")
        )));
    for (kind, list) in [("read", &links.reads), ("user", &links.users)] {
        for (n, link) in list.iter().enumerate() {
            let link = link.clone();
            panel = panel.child(
                text(link.label.clone())
                    .key(format!("reference-{kind}-{n}"))
                    .role("button")
                    .label(format!("Go to {}", link.label))
                    .focusable(true)
                    .tab_always(true)
                    .press_on_return()
                    .preserve_focus_on_press(s.is_typing() || s.renaming.is_some() || s.link_draft)
                    .w_full()
                    .h(28.0)
                    .py(4.0)
                    .truncate_fade()
                    .font(font(12.0, 450.0))
                    .color(t.accent)
                    .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                        s.visit_connection(canvas, owner, &link, tx)
                    }),
            );
        }
    }
    panel
}
