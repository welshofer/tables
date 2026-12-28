use super::{Canvas, Project, Table, charts::Chart};
use rune::{PopupItem, PopupMenu, Tx};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Layer {
    Table(Uuid),
    Chart(Uuid),
}

impl Layer {
    pub(super) fn with_id(self, id: Uuid) -> Self {
        match self {
            Self::Table(_) => Self::Table(id),
            Self::Chart(_) => Self::Chart(id),
        }
    }
}

pub(super) const ITEMS: [(&str, &str); 4] = [
    ("Bring to Front", "bring-front"),
    ("Bring Forward", "bring-forward"),
    ("Send Backward", "send-backward"),
    ("Send to Back", "send-back"),
];

pub(super) fn named(id: &str) -> bool {
    ITEMS.iter().any(|(_, command)| *command == id)
}

pub(super) fn menu(s: &Canvas, mut menu: PopupMenu) -> PopupMenu {
    menu = menu.separator();
    for (title, id) in ITEMS {
        menu = menu.item(PopupItem::new(id, title).enabled(s.can_layer(id)));
    }
    menu
}

impl Project {
    pub(super) fn push_table(&mut self, table: Table) {
        self.stacking = self.layer_order();
        self.stacking.push(Layer::Table(table.id));
        self.tables.push(table);
    }

    pub(super) fn push_chart(&mut self, chart: Chart) {
        self.stacking = self.layer_order();
        self.stacking.push(Layer::Chart(chart.id));
        self.charts.push(chart);
    }

    pub(super) fn layer_order(&self) -> Vec<Layer> {
        // New objects append, and deleted identities cannot survive in a saved order.
        let all: Vec<_> = self
            .tables
            .iter()
            .map(|t| Layer::Table(t.id))
            .chain(self.charts.iter().map(|c| Layer::Chart(c.id)))
            .collect();
        let available: HashSet<_> = all.iter().copied().collect();
        let mut seen = HashSet::new();
        self.stacking
            .iter()
            .chain(&all)
            .copied()
            .filter(|layer| available.contains(layer) && seen.insert(*layer))
            .collect()
    }

    pub(super) fn ordered_tables(&self) -> Vec<usize> {
        let ranks: HashMap<_, _> = self
            .layer_order()
            .into_iter()
            .enumerate()
            .map(|(i, layer)| (layer, i))
            .collect();
        let mut tables = self.selected.clone();
        tables.sort_by_key(|&i| ranks[&Layer::Table(self.tables[i].id)]);
        tables
    }

    fn layer_selection(&self) -> HashSet<Layer> {
        if let Some(i) = self.chart {
            return HashSet::from([Layer::Chart(self.charts[i].id)]);
        }
        let tables = if self.selected.is_empty() {
            std::slice::from_ref(&self.active.0)
        } else {
            &self.selected
        };
        tables
            .iter()
            .map(|&i| Layer::Table(self.tables[i].id))
            .collect()
    }
}

impl Canvas {
    pub(super) fn can_layer(&self, id: &str) -> bool {
        if self.pressing
            || self.project().locked_selection()
            || self.panning
            || self.resizing.is_some()
            || self.pull.is_some()
            || !self.drag_origins.is_empty()
        {
            return false;
        }
        let p = self.project();
        let selected = p.layer_selection();
        let front = matches!(id, "bring-front" | "bring-forward");
        p.layer_order().windows(2).any(|pair| {
            selected.contains(&pair[usize::from(!front)])
                && !selected.contains(&pair[usize::from(front)])
        })
    }

    pub(super) fn layer(&mut self, id: &str, tx: &mut Tx) {
        let p = self.project_mut();
        let selected = p.layer_selection();
        let mut order = p.layer_order();
        match id {
            "bring-front" | "send-back" => {
                let front = id == "bring-front";
                order.sort_by_key(|layer| selected.contains(layer) == front);
            }
            "bring-forward" => {
                for i in (0..order.len().saturating_sub(1)).rev() {
                    if selected.contains(&order[i]) && !selected.contains(&order[i + 1]) {
                        order.swap(i, i + 1);
                    }
                }
            }
            "send-backward" => {
                for i in 1..order.len() {
                    if selected.contains(&order[i]) && !selected.contains(&order[i - 1]) {
                        order.swap(i, i - 1);
                    }
                }
            }
            _ => return,
        }
        p.stacking = order;
        self.changed();
        tx.instant();
    }
}
