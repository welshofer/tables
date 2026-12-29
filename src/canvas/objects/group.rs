use super::{Arc, AtomicBool, Canvas, OFFSET, Ordering, Tables, count};
use crate::canvas::{
    charts::{self, Chart, ChartKind},
    layers::Layer,
};
use rune::Tx;
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Clone)]
pub(super) struct ChartCopy {
    chart: Chart,
    source: Uuid,
    size: [u32; 2],
    pivot: bool,
}

impl Canvas {
    pub(in crate::canvas) fn forget_object_source(&mut self, id: Uuid) {
        if let Some(clip) = &mut self.table_clip
            && !clip.tables.iter().any(|t| t.id == id)
        {
            for copy in clip.charts.iter_mut().filter(|c| c.source == id) {
                copy.source = Uuid::nil();
            }
        }
    }

    fn mixed_snapshot(&self) -> Tables {
        let p = self.project();
        let order = p.object_selection();
        let tables: Vec<_> = p
            .tables
            .iter()
            .enumerate()
            .filter_map(|(i, t)| order.contains(&Layer::Table(t.id)).then_some(i))
            .collect();
        let indices: Vec<_> = p
            .charts
            .iter()
            .enumerate()
            .filter_map(|(i, c)| order.contains(&Layer::Chart(c.id)).then_some(i))
            .collect();
        let mut text: Vec<_> = tables.iter().map(|&i| p.table_text(i, '\t')).collect();
        text.extend(indices.iter().map(|&i| charts::title(self, i).to_owned()));
        let charts: Vec<_> = indices
            .iter()
            .map(|&i| {
                let c = &p.charts[i];
                let t = &p.tables[c.table];
                ChartCopy {
                    chart: c.clone(),
                    source: if c.unlinked || matches!(c.kind, ChartKind::Text | ChartKind::Function)
                    {
                        Uuid::nil()
                    } else {
                        t.id
                    },
                    size: [t.cols, t.rows],
                    pivot: t.pivot.is_some(),
                }
            })
            .collect();
        Tables {
            text: text.join("\n\n"),
            tables: tables.iter().map(|&i| p.tables[i].clone()).collect(),
            charts,
            order,
            project: p.id,
            step: OFFSET,
            sources: vec![],
            reshaped: p.reshaped,
            values: None,
            owned: None,
            origin: None,
        }
    }

    pub(in crate::canvas) fn copy_mixed(&mut self, cut: bool, tx: &mut Tx) {
        if !self.clipboard_active(tx)
            || cut && self.refuse_locked(self.project().locked_selection(), tx)
        {
            return;
        }
        let mut clip = self.mixed_snapshot();
        if clip.tables.iter().any(|t| t.pivot.is_some()) {
            self.refuse("Select a pivot table by itself to copy or cut it.", tx);
            return;
        }
        if clip.single_object() {
            clip.origin = Some((clip.project, clip.reshaped));
            let owned = Arc::new(AtomicBool::new(true));
            let lost = owned.clone();
            let offer = match self.image_offer(&clip.charts[0].chart) {
                Some(image) => {
                    clip.text.clear();
                    image
                }
                None => rune::clipboard::ClipboardOffer::new().text(clip.text.clone()),
            };
            tx.copy_formats(offer.on_lost(move || lost.store(false, Ordering::Release)));
            clip.owned = Some(owned);
        } else {
            tx.copy(clip.text.clone());
        }
        if cut {
            self.delete_mixed(tx);
            self.history.name = Some("Cut".into());
            clip.step = 0.0;
        }
        self.clip = None;
        self.table_clip = Some(clip);
    }

    pub(in crate::canvas) fn duplicate_mixed(&mut self, tx: &mut Tx) {
        if self.command_blocked() {
            return;
        }
        self.end_rename(true);
        self.finish(true, tx);
        let mut clip = self.mixed_snapshot();
        self.history.name = Some("Duplicate".into());
        self.put_mixed(&mut clip, true, tx);
    }

    pub(in crate::canvas) fn paste_mixed(&mut self, tx: &mut Tx) {
        if !self.clipboard_active(tx) {
            return;
        }
        self.end_rename(true);
        self.finish(true, tx);
        let Some(mut clip) = self.table_clip.take() else {
            return;
        };
        self.history.name = Some("Paste".into());
        self.put_mixed(&mut clip, false, tx);
        self.table_clip = Some(clip);
    }

    fn put_mixed(&mut self, clip: &mut Tables, duplicate: bool, tx: &mut Tx) {
        if clip.order.is_empty() {
            return;
        }
        if clip.tables.iter().any(|t| t.pivot.is_some()) {
            self.refuse(
                "Select a pivot table by itself to copy or duplicate it.",
                tx,
            );
            return;
        }
        let p = self.project();
        let here = p.id;
        let tables = clip.tables.clone();
        let charts = clip.charts.clone();
        let mut by = [clip.step; 2];
        if clip.project != here {
            let mut lo = [f32::INFINITY; 2];
            let mut hi = [f32::NEG_INFINITY; 2];
            let boxes = tables.iter().map(|t| (t.position.get(), t.size())).chain(
                charts
                    .iter()
                    .map(|c| (c.chart.position.get(), c.chart.size)),
            );
            for (at, size) in boxes {
                for a in 0..2 {
                    lo[a] = lo[a].min(at[a]);
                    hi[a] = hi[a].max(at[a] + size[a]);
                }
            }
            let to = p.place_object([hi[0] - lo[0], hi[1] - lo[1]], self.world_viewport());
            by = [to[0] - lo[0], to[1] - lo[1]];
        }
        for (position, _) in tables
            .iter()
            .map(|t| (&t.position, t.size()))
            .chain(charts.iter().map(|c| (&c.chart.position, c.chart.size)))
        {
            let at = position.get();
            position.set([at[0] + by[0], at[1] + by[1]]);
        }
        let p = self.project_mut();
        let indices = if tables.is_empty() {
            vec![]
        } else {
            match p.put_tables(tables.clone()) {
                Ok(_) => p.selected.clone(),
                Err(message) => {
                    self.refuse(message, tx);
                    return;
                }
            }
        };
        let mut map = HashMap::new();
        for (old, i) in tables.iter().zip(indices) {
            map.insert(Layer::Table(old.id), Layer::Table(p.tables[i].id));
        }
        for copy in &charts {
            let mut c = copy.chart.clone();
            let source = map
                .get(&Layer::Table(copy.source))
                .and_then(|l| {
                    let Layer::Table(id) = l else { return None };
                    p.tables.iter().position(|t| t.id == *id)
                })
                .or_else(|| {
                    p.tables.iter().position(|t| {
                        clip.source_current(p)
                            && t.id == copy.source
                            && [t.cols, t.rows] == copy.size
                            && (duplicate || !copy.pivot)
                    })
                });
            if let Some(i) = source.filter(|&i| p.has_cells((i, c.range))) {
                c.table = i;
            } else if !matches!(c.kind, ChartKind::Text | ChartKind::Function) {
                c.unlink();
            } else {
                c.table = 0;
            }
            let old = c.id;
            c.id = Uuid::new_v4();
            map.insert(Layer::Chart(old), Layer::Chart(c.id));
            p.push_chart(c);
        }
        let selected: Vec<_> = clip
            .order
            .iter()
            .filter_map(|l| map.get(l).copied())
            .collect();
        let mut order = p.layer_order();
        order.retain(|l| !selected.contains(l));
        order.extend(&selected);
        p.stacking = order;
        p.select_objects(selected);
        p.recalculate();
        clip.tables = tables;
        clip.charts = charts;
        clip.project = here;
        clip.step = OFFSET;
        self.chart_data = None;
        self.find = Default::default();
        self.changed();
        tx.blur();
        tx.instant();
    }

    pub(in crate::canvas) fn delete_mixed(&mut self, tx: &mut Tx) {
        if self.command_blocked() || self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        self.end_rename(true);
        self.finish(true, tx);
        let selected = self.project().object_selection();
        let p = self.project_mut();
        let tables = p
            .tables
            .iter()
            .enumerate()
            .filter(|(_, t)| selected.contains(&Layer::Table(t.id)))
            .map(|(i, _)| i)
            .collect();
        p.charts.retain(|c| !selected.contains(&Layer::Chart(c.id)));
        p.chart = None;
        p.mixed.clear();
        p.selected = tables;
        if !p.selected.is_empty() {
            let settled = self.take_tables();
            self.tell(&settled, tx);
        } else {
            self.clear_references();
        }
        self.history.name = Some("Delete".into());
        self.say(format!("Deleted {}.", count(selected.len(), "object")), tx);
        self.changed();
        tx.instant();
    }
}
