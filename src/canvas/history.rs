//! Undo for the whole workspace. Each settled change to any canvas becomes one step, so a
//! new command can be undone without recording anything itself. Sheets are copy-on-write:
//! a step shares the cell blocks that did not change.

use super::google::Auto;
use super::{Canvas, Project, Table, charts::Chart, clipboard::CellMove, count, layout::GRID_ZOOM};
use crate::engine::Pos;
use rune::{LiveRegion, Tx};
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use uuid::Uuid;

const LIMIT: usize = 200;

/// What a step can change. The camera, the disclosure state and the Google link are not
/// part of it, so undo never moves the view on its own or rewinds a sync.
struct Content {
    name: String,
    tables: Vec<Table>,
    charts: Vec<Chart>,
    stacking: Vec<super::layers::Layer>,
}

/// Where someone was working. Kept current so undo returns there, but never a step itself.
#[derive(Clone, PartialEq)]
pub(super) struct Place {
    order: Vec<usize>,
    active: (usize, Pos),
    far: Option<Pos>,
    headed: Option<super::several::Headed>,
    selected: Vec<usize>,
    mixed: Vec<super::layers::Layer>,
    chart: Option<usize>,
}

#[derive(Clone)]
struct Page {
    id: Uuid,
    content: Rc<Content>,
    place: Place,
    /// The time and the luck that its results come from.
    moment: (u64, f64),
}

pub(super) struct Gesture(Page);

/// Every canvas as it was, for a change of several parts that mustn’t stay half done.
#[cfg(target_os = "macos")]
pub(super) struct Kept(State);

#[derive(Clone)]
struct State {
    pages: Vec<Page>,
    deleted: Vec<Uuid>,
    current: Uuid,
}

/// Which cells of which table of which canvas changed places.
type Moves = Vec<(Uuid, Uuid, CellMove)>;

struct Step {
    serial: u64,
    before: State,
    after: State,
    // The canvas that changed, which is where undo and redo take you.
    at: Uuid,
    /// What came from Google. Undoing it would send Google's edits back out.
    merge: bool,
    reorder: bool,
    script: Option<String>,
    name: Option<String>,
    moves: Moves,
    agent: Option<String>,
}

#[derive(Default)]
pub(super) struct History {
    pub(super) name: Option<String>,
    pub(super) serial: u64,
    now: Option<State>,
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    // Canvases undo took away, kept whole in case redo brings them back.
    parked: Vec<Project>,
    pub(super) reorder: bool,
    group: Option<(State, String, Moves)>,
}

impl History {
    pub(super) fn name_agent(&mut self, who: &str) -> Option<Uuid> {
        if let Some(step) = self.undo.back_mut() {
            if step.agent.is_some() {
                return None;
            }
            step.agent = Some(who.into());
            if step.script.is_none() {
                step.name = Some(format!("Changes by {who}"));
            }
            return Some(step.at);
        }
        None
    }

    pub(super) fn agent_title(&self, redo: bool) -> Option<String> {
        let step = if redo {
            self.redo.last()
        } else {
            self.undo.back()
        }?;
        if step.script.is_some() {
            return None;
        }
        Some(format!(
            "{} Changes by {}",
            if redo { "Redo" } else { "Undo" },
            step.agent.as_ref()?
        ))
    }

    pub(super) fn agent_table(&self, pivots: &[Uuid]) -> Option<(Uuid, Uuid)> {
        let step = self.undo.back()?;
        let mut changed = None;
        for page in &step.after.pages {
            for table in page
                .content
                .tables
                .iter()
                .filter(|t| t.pivot.is_none() || pivots.contains(&t.id))
            {
                let before = step
                    .before
                    .page(page.id)
                    .and_then(|p| p.content.tables.iter().find(|t| t.id == table.id));
                if before.is_some_and(|t| t.alike(table)) {
                    continue;
                }
                if changed.is_some() {
                    return None;
                }
                changed = Some((page.id, table.id));
            }
        }
        changed
    }

    pub(super) fn committed(&self, id: Uuid) -> Option<(&str, &[Table], &[Chart])> {
        let content = &self.now.as_ref()?.page(id)?.content;
        Some((&content.name, &content.tables, &content.charts))
    }

    /// Which step Undo would take back now.
    pub(super) fn last(&self) -> Option<u64> {
        self.undo.back().map(|step| step.serial)
    }

    /// Makes the last step a part of the one before it.
    pub(super) fn join(&mut self) {
        if self.undo.len() > 1
            && let Some(last) = self.undo.pop_back()
            && let Some(step) = self.undo.back_mut()
        {
            step.after = last.after;
        }
    }

    /// Makes one step of all that an agent did after some step, as far as nobody else did anything
    /// in between.
    #[cfg(target_os = "macos")]
    pub(super) fn join_agent(&mut self, who: &str, since: Option<u64>) {
        let own = |step: &Step| {
            step.agent.as_deref() == Some(who) && since.is_none_or(|since| step.serial > since)
        };
        while self.undo.len() > 1 && self.undo.iter().rev().take(2).all(own) {
            let last = self.undo.pop_back().expect("the last step");
            let step = self.undo.back_mut().expect("the step before it");
            step.after = last.after;
            step.at = last.at;
            step.reorder |= last.reorder;
            step.moves.extend(last.moves);
        }
    }

    pub(super) fn grouped(&self) -> bool {
        self.group.is_some()
    }

    pub(super) fn script_table(&self, id: Uuid) -> Option<&Table> {
        self.group
            .as_ref()?
            .0
            .pages
            .iter()
            .flat_map(|page| &page.content.tables)
            .find(|table| table.id == id)
    }

    pub(super) fn title(&self, redo: bool) -> Option<String> {
        let step = if redo {
            self.redo.last()
        } else {
            self.undo.back()
        }?;
        Some(format!(
            "{} {}",
            if redo { "Redo" } else { "Undo" },
            step.name.as_ref()?
        ))
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// A canvas deleted for good leaves every step. A moment when it was the only one no longer
    /// exists, so nothing on the far side of that moment can be reached.
    pub(super) fn forget(&mut self, id: Uuid) {
        let steps = self.undo.iter_mut().chain(&mut self.redo);
        for state in steps
            .flat_map(|s| [&mut s.before, &mut s.after])
            .chain(&mut self.now)
        {
            state.pages.retain(|page| page.id != id);
            state.deleted.retain(|gone| *gone != id);
        }
        // Both lists run toward the present.
        let gap = |s: &Step| s.before.pages.is_empty() || s.after.pages.is_empty();
        if let Some(i) = self.undo.iter().rposition(gap) {
            self.undo.drain(..=i);
        }
        if let Some(i) = self.redo.iter().rposition(gap) {
            self.redo.drain(..=i);
        }
        let changes = |s: &Step| !s.before.same_content(&s.after) || s.reorder && s.at != id;
        self.undo.retain(changes);
        self.redo.retain(changes);
    }
}

impl Content {
    fn same(&self, other: &Self) -> bool {
        self.name == other.name
            && self.tables.len() == other.tables.len()
            && self.charts.len() == other.charts.len()
            && self
                .tables
                .iter()
                .zip(&other.tables)
                .all(|(a, b)| a.same(b))
            && self
                .charts
                .iter()
                .zip(&other.charts)
                .all(|(a, b)| a.same(b))
    }

    fn of(p: &Project) -> Self {
        Self {
            name: p.name.clone(),
            tables: p.tables.clone(),
            charts: p.charts.clone(),
            stacking: p.layer_order(),
        }
    }

    fn matches(&self, p: &Project) -> bool {
        self.name == p.name
            && self.stacking == p.layer_order()
            && self.tables.len() == p.tables.len()
            && self.charts.len() == p.charts.len()
            && self.tables.iter().zip(&p.tables).all(|(a, b)| a.same(b))
            && self.charts.iter().zip(&p.charts).all(|(a, b)| a.same(b))
    }
}

impl Place {
    pub(super) fn restore_selection(&self, p: &mut Project) {
        p.active = self.active;
        p.far = self.far;
        p.headed.clone_from(&self.headed);
        p.decimal_cache.set(None);
        p.selected.clone_from(&self.selected);
        p.chart = self.chart;
        p.mixed.clone_from(&self.mixed);
    }
    pub(super) fn of(p: &Project) -> Self {
        Self {
            order: p.order.clone(),
            active: p.active,
            far: p.far,
            headed: p.heading(),
            selected: p.selected.clone(),
            mixed: p.mixed.clone(),
            chart: p.chart,
        }
    }
}

impl Page {
    fn restore(&self, p: &mut Project) {
        // Which Google tab a table belongs to is a fact about Google, not an edit.
        let agreed = p.google.as_ref().and_then(|link| link.baseline.as_ref());
        let linked = agreed.is_some();
        let tabs: Vec<_> = match agreed {
            Some(base) => {
                let tabs = base.snapshot.tables.iter();
                tabs.map(|t| (t.id, t.sheet_id)).collect()
            }
            None => p.tables.iter().map(|t| (t.id, t.sheet_id)).collect(),
        };
        p.name.clone_from(&self.content.name);
        p.tables.clone_from(&self.content.tables);
        p.charts.clone_from(&self.content.charts);
        p.stacking.clone_from(&self.content.stacking);
        for t in &mut p.tables {
            match tabs.iter().find(|(id, _)| *id == t.id) {
                Some((_, tab)) => t.sheet_id = *tab,
                // Its tab is gone, or belongs to another table by now.
                None if linked => t.sheet_id = None,
                None => {}
            }
        }
        p.order.clone_from(&self.place.order);
        self.place.restore_selection(p);
        p.reshaped += 1;
        p.results.at(self.moment, &p.tables);
        p.refresh();
        p.leave_rows();
    }
}

impl State {
    fn same_values(&self, other: &Self) -> bool {
        self.pages.len() == other.pages.len()
            && self.pages.iter().zip(&other.pages).all(|(a, b)| {
                a.id == b.id && (Rc::ptr_eq(&a.content, &b.content) || a.content.same(&b.content))
            })
    }

    fn action_name(&self, before: &Self, at: Uuid) -> Option<String> {
        let (from, to) = (before.page(at)?, self.page(at)?);
        let (from, to) = (&from.content, &to.content);
        let count = |verb, n, one, many| match n {
            1 => format!("{verb} {one}"),
            n => format!("{verb} {n} {many}"),
        };
        let ids = |tables: &[Table]| tables.iter().map(|t| t.id).collect::<HashSet<_>>();
        let (old, new) = (ids(&from.tables), ids(&to.tables));
        let added = new.difference(&old).count();
        let removed = old.difference(&new).count();
        if added > 0 && removed == 0 {
            return Some(count("Add", added, "Table", "Tables"));
        }
        if removed > 0 && added == 0 {
            return Some(count("Delete", removed, "Table", "Tables"));
        }
        let moved: Vec<_> = to
            .tables
            .iter()
            .filter_map(|t| {
                let old = from.tables.iter().find(|old| old.id == t.id)?;
                (!old.same(t)).then_some((old, t))
            })
            .collect();
        if !moved.is_empty()
            && from.name == to.name
            && moved.iter().all(|(old, new)| old.alike(new))
            && from.charts.len() == to.charts.len()
            && from.charts.iter().zip(&to.charts).all(|(a, b)| a.same(b))
        {
            return Some(count("Move", moved.len(), "Table", "Tables"));
        }
        None
    }
    fn page(&self, id: Uuid) -> Option<&Page> {
        self.pages.iter().find(|page| page.id == id)
    }

    fn same_content(&self, other: &Self) -> bool {
        self.pages.len() == other.pages.len()
            && self
                .pages
                .iter()
                .zip(&other.pages)
                .all(|(a, b)| a.id == b.id && Rc::ptr_eq(&a.content, &b.content))
    }

    /// The canvas to show for a change: the open one if it changed, otherwise the first that did.
    fn changed(&self, before: &Self) -> Uuid {
        let differs = |id: Uuid| match (self.page(id), before.page(id)) {
            (Some(a), Some(b)) => !Rc::ptr_eq(&a.content, &b.content),
            _ => true,
        };
        let mut ids = self.pages.iter().chain(&before.pages).map(|page| page.id);
        if self.page(self.current).is_some() && differs(self.current) {
            return self.current;
        }
        ids.find(|&id| differs(id)).unwrap_or(self.current)
    }
}

impl Step {
    /// What going back or forward over this step does, for someone who can't see it happen.
    fn describe(&self, redo: bool) -> String {
        if let Some(name) = &self.script {
            return format!("{} Script “{name}”.", if redo { "Redid" } else { "Undid" });
        }
        if let Some(who) = &self.agent {
            return format!("{} changes by {who}.", if redo { "Redid" } else { "Undid" });
        }
        let (from, to) = match redo {
            true => (&self.before, &self.after),
            false => (&self.after, &self.before),
        };
        // A blank canvas that stands in for the last one deleted isn't news.
        if let Some(page) = to.pages.iter().find(|p| from.deleted.contains(&p.id)) {
            return format!("Brought back “{}”.", page.content.name);
        }
        if let Some(page) = from.pages.iter().find(|p| to.deleted.contains(&p.id)) {
            return format!("Moved “{}” to Recently Deleted.", page.content.name);
        }
        let verb = if redo { "Redid" } else { "Undid" };
        if from
            .pages
            .iter()
            .map(|p| p.id)
            .ne(to.pages.iter().map(|p| p.id))
            && from.pages.len() == to.pages.len()
            && from.pages.iter().all(|p| {
                to.page(p.id)
                    .is_some_and(|q| Rc::ptr_eq(&p.content, &q.content))
            })
        {
            return format!("{verb} a canvas-list move.");
        }
        let (from, to) = match (from.page(self.at), to.page(self.at)) {
            (Some(from), Some(to)) => (&from.content, &to.content),
            (None, Some(to)) => return format!("Brought back “{}”.", to.content.name),
            (Some(from), None) => return format!("Removed “{}”.", from.content.name),
            (None, None) => return format!("{verb} a change."),
        };
        let twin = |tables: &'_ [Table], id| tables.iter().position(|t| t.id == id);
        let came = to
            .tables
            .iter()
            .filter(|t| twin(&from.tables, t.id).is_none());
        let left = from
            .tables
            .iter()
            .filter(|t| twin(&to.tables, t.id).is_none());
        let mut edited: Vec<_> = to
            .tables
            .iter()
            .filter(|t| twin(&from.tables, t.id).is_some_and(|i| !from.tables[i].same(t)))
            .collect();
        // Those that only made room aren't what it was about.
        let more = |t: &&Table| twin(&from.tables, t.id).is_some_and(|i| !from.tables[i].alike(t));
        if edited.iter().any(more) {
            edited.retain(more);
        }
        let names = |tables: Vec<&Table>| tables.iter().map(|t| t.name.clone()).collect();
        let lists: [Vec<String>; 3] = [names(came.collect()), names(left.collect()), names(edited)];
        match lists.each_ref().map(Vec::as_slice) {
            [[name], [], _] => format!("Brought back “{name}”."),
            [[], [name], _] => format!("Removed “{name}”."),
            [[], [], [name]] => format!("{verb} a change to “{name}”."),
            [[], [], []] => format!("{verb} a change to “{}”.", to.name),
            lists => {
                let tables = lists.iter().map(|names| names.len()).sum();
                format!("{verb} changes to {}.", count(tables, "table"))
            }
        }
    }
}

impl Canvas {
    pub(super) fn gesture(&self) -> Gesture {
        Gesture(self.state().page(self.project().id).unwrap().clone())
    }

    pub(super) fn cancel_gesture(&mut self, gesture: Gesture) {
        if let Some(p) = self.projects.iter_mut().find(|p| p.id == gesture.0.id) {
            gesture.0.restore(p);
        }
        self.changed();
    }

    #[cfg(target_os = "macos")]
    pub(super) fn keep(&self) -> Kept {
        Kept(self.state())
    }

    #[cfg(target_os = "macos")]
    pub(super) fn put_back(&mut self, kept: &Kept) {
        for p in &mut self.projects {
            if let Some(page) = kept.0.page(p.id)
                && !page.content.matches(p)
            {
                page.restore(p);
                p.moves.clear();
            }
        }
    }

    fn state(&self) -> State {
        let last = self.history.now.as_ref();
        State {
            pages: self
                .projects
                .iter()
                .map(|p| Page {
                    id: p.id,
                    content: last
                        .and_then(|s| s.page(p.id))
                        .filter(|page| page.content.matches(p))
                        .map_or_else(|| Rc::new(Content::of(p)), |page| page.content.clone()),
                    place: Place::of(p),
                    moment: p.results.moment(),
                })
                .collect(),
            deleted: self.deleted.iter().map(|p| p.id).collect(),
            current: self.project().id,
        }
    }

    /// Turns whatever changed since the last call into one step. Runs after every handled
    /// event, but waits for a drag to finish so that a whole gesture is a single step.
    /// Says whether something had to make room for it.
    pub(super) fn record(&mut self) -> bool {
        if self.agent_staging {
            return false;
        }
        self.record_step(false)
    }

    /// The same for what just came from Google.
    pub(super) fn record_merge(&mut self) {
        self.record_step(true);
    }

    /// Whether a change made now can be a step of its own.
    pub(super) fn settled(&self) -> bool {
        !self.initial_layout
            && self.mixed_gesture.is_none()
            && self.resizing.is_none()
            && self.moving.is_none()
            && self.carrying.is_none()
            && self.drag_origins.is_empty()
            && self.slider_drag.is_none()
            && self.fading.is_none()
    }

    fn record_step(&mut self, merge: bool) -> bool {
        if !self.settled() {
            return false;
        }
        // The rows of a script go to their groups once it is done.
        let regrouped = self.history.group.is_none() && self.regroup(true);
        if regrouped {
            self.changed();
        }
        let moves: Moves = self
            .projects
            .iter()
            .flat_map(|p| p.moves.iter().map(|&(id, edit)| (p.id, id, edit)))
            .collect();
        self.check_cut();
        let reorder = std::mem::take(&mut self.history.reorder);
        let mut after = self.state();
        let moved = self.push_aside(&after);
        if moved {
            self.changed();
            after = self.state();
        }
        let before = self.history.now.replace(after.clone());
        let name = self.history.name.take();
        let moved = moved || regrouped;
        let Some(before) = before.filter(|b| !after.same_content(b) || reorder) else {
            return regrouped;
        };
        for (_, id, _) in &moves {
            self.forget_object_source(*id);
        }
        self.check_cut_cells(None);
        if let Some((.., earlier)) = &mut self.history.group {
            earlier.extend(moves);
            return moved;
        }
        let at = after.changed(&before);
        let name = if merge {
            None
        } else {
            name.or_else(|| after.action_name(&before, at))
        };
        let h = &mut self.history;
        h.serial = h.serial.saturating_add(1);
        h.undo.push_back(Step {
            serial: h.serial,
            before,
            after,
            at,
            merge,
            reorder,
            script: None,
            name,
            moves,
            agent: None,
        });
        if h.undo.len() > LIMIT {
            h.undo.pop_front();
        }
        h.redo.clear();
        h.parked.clear();
        moved
    }

    pub(super) fn begin_script_step(&mut self, name: String) {
        self.record();
        self.history.group = Some((self.state(), name, vec![]));
    }

    pub(super) fn script_changed(&self) -> bool {
        self.history
            .group
            .as_ref()
            .is_some_and(|(before, ..)| !self.state().same_values(before))
    }

    pub(super) fn end_script_step(&mut self, keep: bool, tx: &mut Tx) {
        self.regroup(false);
        self.record();
        let Some((before, name, moves)) = self.history.group.take() else {
            return;
        };
        #[cfg(target_os = "macos")]
        let client = self.scripts.agent_client.take();
        let after = self.state();
        if after.same_values(&before) {
            return;
        }
        let at = after.changed(&before);
        if !keep {
            self.go_to(&before, at, false, tx);
            tx.announce(format!("Undid Script “{name}”."), LiveRegion::Polite);
        } else {
            self.history.serial = self.history.serial.saturating_add(1);
            self.history.undo.push_back(Step {
                serial: self.history.serial,
                before,
                after,
                at,
                merge: false,
                reorder: false,
                name: Some(format!("Script “{name}”")),
                script: Some(name),
                moves,
                agent: None,
            });
            if self.history.undo.len() > LIMIT {
                self.history.undo.pop_front();
            }
            self.history.redo.clear();
            self.history.parked.clear();
            #[cfg(target_os = "macos")]
            if let Some(who) = client {
                super::agent_changes::changed(
                    self,
                    "run_script",
                    &who,
                    (at, None),
                    &serde_json::Value::Null,
                    &[],
                    tx,
                );
            }
        }
        self.changed();
    }

    /// Moves what tables would cover that have grown since the last step.
    fn push_aside(&self, after: &State) -> bool {
        let mut moved = false;
        for p in &self.projects {
            let before = self.history.now.as_ref().and_then(|now| now.page(p.id));
            let Some((before, after)) = before.zip(after.page(p.id)) else {
                continue;
            };
            if Rc::ptr_eq(&before.content, &after.content) {
                continue;
            }
            // One that someone moved is where they want it.
            let grown = p.tables.iter().enumerate().filter_map(|(i, t)| {
                let place = t.position.get();
                let mut twins = before.content.tables.iter();
                let twin = twins.find(|twin| twin.id == t.id && twin.position.get() == place)?;
                if twin
                    .pivot
                    .as_ref()
                    .zip(t.pivot.as_ref())
                    .is_some_and(|(a, b)| !a.same_definition(b))
                {
                    return None;
                }
                Some((i, twin.size()))
            });
            moved |= p.push_aside(&grown.collect::<Vec<_>>());
        }
        moved
    }

    pub(super) fn undo(&mut self, redo: bool, tx: &mut Tx) {
        if matches!(
            self.renaming,
            Some(super::Rename::Axis(..) | super::Rename::AxisTitle(..))
        ) {
            self.end_rename(false);
            tx.blur();
            tx.instant();
            return;
        }
        if self.sizing.is_some() || self.number_draft.is_some() {
            self.end_size(false, tx);
            self.end_number_field(false, tx);
            tx.blur();
            tx.instant();
            return;
        }
        self.custom_format = None;
        self.ranging = None;
        self.end_caption(true);
        self.end_note();
        self.end_text(tx);
        self.record();
        if !redo && self.stop_images(tx) {
            return;
        }
        let pending = if redo {
            self.history.redo.last()
        } else {
            self.history.undo.back()
        };
        if pending.is_some_and(|s| {
            s.reorder
                && self
                    .projects
                    .iter()
                    .any(|p| p.id == s.at && p.google.is_some())
        }) {
            self.refuse(super::moving::LINKED, tx);
            return;
        }
        let step = if redo {
            self.history.redo.pop()
        } else {
            self.history.undo.pop_back()
        };
        let Some(step) = step else {
            tx.announce(
                if redo {
                    "Nothing to redo"
                } else {
                    "Nothing to undo"
                },
                LiveRegion::Polite,
            );
            return;
        };
        if redo {
            self.check_cut_moves(step.moves.iter().copied());
        } else {
            self.check_cut_moves(
                step.moves
                    .iter()
                    .rev()
                    .map(|&(p, t, edit)| (p, t, edit.inverse())),
            );
        }
        self.go_to(
            if redo { &step.after } else { &step.before },
            step.at,
            step.reorder,
            tx,
        );
        let mut said = step.describe(redo);
        if let Some(link) = self.project_mut().google.as_mut().filter(|_| step.merge) {
            match (redo, link.live) {
                (false, Auto::Both) => {
                    (link.live, link.undone) = (Auto::Paused, 1);
                    said += " Sync paused, so Google Sheets keeps its version.";
                }
                (false, Auto::Paused) if link.undone > 0 => link.undone += 1,
                (true, Auto::Paused) if link.undone > 0 => {
                    link.undone -= 1;
                    if link.undone == 0 {
                        link.live = Auto::Both;
                        said += " Sync goes on.";
                    }
                }
                _ => {}
            }
        }
        self.say(said, tx);
        if redo {
            self.history.undo.push_back(step);
        } else {
            self.history.redo.push(step);
        }
        tx.instant();
    }

    fn go_to(&mut self, to: &State, at: Uuid, reorder: bool, tx: &mut Tx) {
        let current = self.project().id;
        // Chart-only restores advance the epoch even when every table is unchanged.
        let single_source =
            self.table_clip
                .as_ref()
                .and_then(|c| c.origin)
                .filter(|&(id, epoch)| {
                    self.projects.iter().find(|p| p.id == id).is_some_and(|p| {
                        p.reshaped == epoch
                            && to.page(id).is_some_and(|page| {
                                page.content.tables.len() == p.tables.len()
                                    && page
                                        .content
                                        .tables
                                        .iter()
                                        .zip(&p.tables)
                                        .all(|(a, b)| a.same(b))
                            })
                    })
                });
        let focused = tx
            .focused()
            .and_then(|key| key.strip_prefix("canvas-open-"))
            .and_then(|id| Uuid::parse_str(id).ok());
        let order_only = !reorder
            && to.pages.len() == self.projects.len()
            && to.pages.iter().all(|page| {
                self.projects
                    .iter()
                    .find(|p| p.id == page.id)
                    .is_some_and(|p| page.content.matches(p))
            });
        // Move canvases whole, so one that returns keeps its link and its place on screen.
        for i in (0..self.projects.len()).rev() {
            let id = self.projects[i].id;
            if to.page(id).is_none() {
                let project = self.projects.remove(i);
                if to.deleted.contains(&id) {
                    self.deleted.insert(0, project);
                } else {
                    self.history.parked.push(project);
                }
            }
        }
        for (i, page) in to.pages.iter().enumerate() {
            if !self.projects.iter().any(|p| p.id == page.id) {
                let Some(project) = [&mut self.deleted, &mut self.history.parked]
                    .into_iter()
                    .find_map(|list| {
                        let i = list.iter().position(|p| p.id == page.id)?;
                        Some(list.remove(i))
                    })
                else {
                    continue;
                };
                self.projects.insert(i.min(self.projects.len()), project);
            }
            if let Some(from) = self.projects.iter().position(|p| p.id == page.id) {
                let project = self.projects.remove(from);
                self.projects.insert(i.min(self.projects.len()), project);
            }
            if let Some(p) = self.projects.iter_mut().find(|p| p.id == page.id)
                && (!page.content.matches(p) || reorder && page.id == at)
            {
                page.restore(p);
            }
        }
        let find = |id: Uuid| self.projects.iter().position(|p| p.id == id);
        self.current = (if order_only { find(current) } else { find(at) })
            .or_else(|| find(to.current))
            .unwrap_or(self.current)
            .min(self.projects.len() - 1);
        self.projects[self.current].ensure_calculated();
        if let Some(before) = single_source
            && let Some(p) = self.projects.iter().find(|p| p.id == before.0)
            && let Some(clip) = self.table_clip.as_mut()
        {
            clip.keep_single_source(before, p);
        }

        self.check_cut();
        self.check_cut_cells(reorder.then_some(at));
        self.chart_data = None;
        self.picking = None;
        self.tab_run = None;
        self.notice = None;
        self.find = Default::default();
        self.history.now = None;
        self.history.now = Some(self.state());
        self.changed();
        let p = self.project();
        if p.cells_selected() && p.zoom >= GRID_ZOOM {
            self.reveal_cell(p.active.0, p.active.1);
        }
        if p.zoom < GRID_ZOOM && Self::canvas_keyboard(tx) {
            tx.focus(
                match p.chart {
                    Some(i) => format!("chart-{i}"),
                    None => format!("table-{}", p.selected.last().copied().unwrap_or(p.active.0)),
                },
                true,
            );
        }
        if order_only && let Some(id) = focused {
            self.restore_canvas_focus(id, tx);
        }
    }
}
