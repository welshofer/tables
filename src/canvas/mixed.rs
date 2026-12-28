use super::{Canvas, Project, layers::Layer, layout};
use rune::{Drag, Phase, Tx};

pub(super) struct Gesture {
    old: Vec<Layer>,
    place: super::history::Place,
    origins: Vec<(Layer, [f32; 2])>,
    moved: bool,
}

impl Project {
    pub(super) fn object_selection(&self) -> Vec<Layer> {
        if !self.mixed.is_empty() {
            return self
                .layer_order()
                .into_iter()
                .filter(|l| self.mixed.contains(l))
                .collect();
        }
        if let Some(i) = self.chart {
            return vec![Layer::Chart(self.charts[i].id)];
        }
        self.selected
            .iter()
            .map(|&i| Layer::Table(self.tables[i].id))
            .collect()
    }
    pub(super) fn object_box(&self, l: Layer) -> Option<([f32; 2], [f32; 2])> {
        match l {
            Layer::Table(id) => self
                .tables
                .iter()
                .find(|t| t.id == id)
                .map(|t| (t.position.get(), t.size())),
            Layer::Chart(id) => self
                .charts
                .iter()
                .find(|c| c.id == id)
                .map(|c| (c.position.get(), c.size)),
        }
    }
    pub(super) fn object_position(&self, l: Layer, at: [f32; 2]) {
        let position = match l {
            Layer::Table(id) => self.tables.iter().find(|t| t.id == id).map(|t| &t.position),
            Layer::Chart(id) => self.charts.iter().find(|c| c.id == id).map(|c| &c.position),
        };
        if let Some(position) = position {
            position.set(at);
        }
    }
    pub(super) fn select_objects(&mut self, layers: Vec<Layer>) {
        let layers: Vec<_> = layers
            .into_iter()
            .filter(|l| self.object_box(*l).is_some())
            .collect();
        self.chart = None;
        self.selected.clear();
        self.far = None;
        self.mixed.clear();
        if layers.iter().all(|l| matches!(l, Layer::Table(_))) {
            self.selected = layers
                .iter()
                .filter_map(|l| {
                    let Layer::Table(id) = l else { return None };
                    self.tables.iter().position(|t| t.id == *id)
                })
                .collect();
        } else if let Some(l) = layers.last() {
            match l {
                Layer::Table(id) => self
                    .selected
                    .push(self.tables.iter().position(|t| t.id == *id).unwrap()),
                Layer::Chart(id) => self.chart = self.charts.iter().position(|c| c.id == *id),
            }
            if layers.len() > 1 {
                self.mixed = layers;
            }
        }
    }
    pub(super) fn object_locked(&self, l: Layer) -> bool {
        match l {
            Layer::Table(id) => self.tables.iter().any(|t| t.id == id && t.locked),
            Layer::Chart(id) => self.charts.iter().any(|c| c.id == id && c.locked),
        }
    }
}

impl Canvas {
    pub(super) fn unavailable_mixed(&mut self, tx: &mut Tx) -> bool {
        if self.project().mixed.is_empty() {
            return false;
        }
        self.notice = Some("Select one object to use this command.");
        tx.announce(self.notice.unwrap(), rune::LiveRegion::Assertive);
        true
    }
    pub(super) fn toggle_object(&mut self, layer: Layer, tx: &mut Tx) {
        if self.busy() || self.pressing || self.project().object_box(layer).is_none() {
            return;
        }
        self.end_rename(true);
        self.finish(true, tx);
        self.chart_data = None;
        let mut selected = self.project().object_selection();
        if selected.contains(&layer) {
            selected.retain(|l| *l != layer);
        } else {
            selected.push(layer);
        }
        self.project_mut().select_objects(selected);
        tx.blur();
        self.changed();
        tx.instant();
    }
    pub(super) fn mixed_drag(&mut self, source: Option<Layer>, d: &mut Drag, tx: &mut Tx) -> bool {
        let Some(source) = source else { return false };
        let shift = d.press_mods.shift;
        if d.phase == Phase::Down {
            let old = self.project().object_selection();
            let p = self.project();
            let tables = p.zoom < layout::GRID_ZOOM && p.selected.len() > 1;
            if !shift && ((p.mixed.is_empty() && !tables) || !old.contains(&source)) {
                self.project_mut().mixed.clear();
                return false;
            }
            let place = super::history::Place::of(self.project());
            self.end_range(false, tx);
            self.end_rename(true);
            self.finish(true, tx);
            self.chart_data = None;
            let p = self.project_mut();
            let mut selection = old.clone();
            if !selection.contains(&source) {
                selection.push(source);
            }
            let origins = selection
                .iter()
                .filter_map(|&l| p.object_box(l).map(|(at, _)| (l, at)))
                .collect();
            p.select_objects(selection);
            self.mixed_gesture = Some(Gesture {
                old,
                place,
                origins,
                moved: false,
            });
            self.pressing = true;
            tx.blur();
            tx.instant();
            return true;
        }
        let Some(mut g) = self.mixed_gesture.take() else {
            return false;
        };
        g.moved |= d.dx.hypot(d.dy) > layout::DRAG_THRESHOLD;
        let p = self.project();
        let by = p.logical([d.dx, d.dy]);
        let locked = g.origins.iter().any(|(l, _)| p.object_locked(*l));
        if !locked || d.cancelled() || !g.moved {
            let by = if d.cancelled() || !g.moved {
                [0.0; 2]
            } else {
                layout::held(g.origins.iter().map(|(_, at)| *at), by)
            };
            for &(l, at) in &g.origins {
                p.object_position(l, [at[0] + by[0], at[1] + by[1]]);
            }
        } else {
            self.refuse_locked(true, tx);
        }
        if d.phase == Phase::Up {
            if d.cancelled() {
                g.place.restore_selection(self.project_mut());
            } else if !g.moved {
                let mut selection = if shift { g.old } else { vec![] };
                if selection.contains(&source) {
                    selection.retain(|x| *x != source);
                } else {
                    selection.push(source);
                }
                self.project_mut().select_objects(selection);
                if !shift
                    && self.project().zoom < layout::GRID_ZOOM
                    && let Layer::Table(id) = source
                    && let Some(i) = self.project().tables.iter().position(|t| t.id == id)
                {
                    self.jump_table(i, tx);
                }
            }
            self.pressing = false;
            self.changed();
        } else {
            self.mixed_gesture = Some(g);
        }
        tx.instant();
        true
    }
    pub(super) fn nudge_mixed(&mut self, by: [f32; 2], tx: &mut Tx) {
        let p = self.project();
        let selected = p.object_selection();
        if self.refuse_locked(
            selected.iter().any(|&l| self.project().object_locked(l)),
            tx,
        ) {
            return;
        }
        let p = self.project();
        let origins: Vec<_> = selected
            .iter()
            .filter_map(|&l| p.object_box(l).map(|(at, _)| (l, at)))
            .collect();
        let by = layout::held(origins.iter().map(|(_, at)| *at), by);
        for (l, at) in origins {
            p.object_position(l, [at[0] + by[0], at[1] + by[1]]);
        }
        self.changed();
        tx.instant();
    }
}
