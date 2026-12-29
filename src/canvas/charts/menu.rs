use super::{Canvas, ChartKind, Rename};
use rune::{PopupAnchor, PopupItem, PopupMenu, Tx};
use uuid::Uuid;

impl Canvas {
    pub(in crate::canvas) fn chart_menu(
        &mut self,
        project: Uuid,
        chart: Uuid,
        at: impl Into<PopupAnchor>,
        tx: &mut Tx,
    ) {
        let Some((p, i)) = self.object_at(project, chart, true, tx) else {
            return;
        };
        if p != self.current {
            self.switch_project(p, tx);
        }
        if self.project().chart != Some(i) {
            self.select_chart(i, tx);
        }
        let words = self.project().charts[i].kind == ChartKind::Text;
        let plot = self.project().charts[i].plot.is_some();
        let image = self.project().charts[i].image.is_some();
        let edit = if words {
            "Edit Text"
        } else if plot {
            "Edit Function"
        } else if image {
            "Replace Image…"
        } else {
            "Edit Data"
        };
        let menu = PopupMenu::new().item(PopupItem::new("edit-object", edit));
        let menu = if words {
            menu
        } else {
            menu.item(PopupItem::new(
                "rename-chart",
                match (plot, image) {
                    (true, _) => "Rename Plot",
                    (_, true) => "Rename Image",
                    _ => "Rename Chart",
                },
            ))
        };
        let menu = menu
            .separator()
            .item(PopupItem::new("duplicate", "Duplicate"))
            .item(PopupItem::new("delete", "Delete").destructive(true));
        let menu = super::super::layers::menu(self, menu);
        let menu = super::super::locks::menu(self, menu);
        tx.popup_menu(menu, at, move |s: &mut Canvas, picked, tx| {
            let Some(picked) = picked else { return };
            let Some((p, i)) = s.object_at(project, chart, true, tx) else {
                return;
            };
            let current_words = s.projects[p].charts[i].kind == ChartKind::Text;
            let current_plot = s.projects[p].charts[i].plot.is_some();
            let current_image = s.projects[p].charts[i].image.is_some();
            if matches!(picked, "edit-object" | "rename-chart")
                && (words, plot, image) != (current_words, current_plot, current_image)
            {
                s.refuse("This object has changed. Open its menu again.", tx);
                return;
            }
            if p != s.current {
                s.switch_project(p, tx);
            }
            if picked == "delete" {
                if matches!(s.renaming, Some(Rename::AxisTitle(id, _)) if id == chart) {
                    s.end_rename(false);
                }
                s.select_chart(i, tx);
            } else if !super::super::layers::named(picked) || s.project().chart != Some(i) {
                s.open_object(project, chart, true, tx);
            }
            match picked {
                "edit-object" if words => s.edit_text(tx),
                "edit-object" if image => s.replace_image(tx),
                "edit-object" => s.edit_chart(tx),
                "rename-chart" => s.rename(Rename::Chart(i), tx),
                "duplicate" => s.duplicate_objects(tx),
                "delete" => s.remove_chart(tx),
                id if super::super::layers::named(id) => s.act(id, tx),
                id @ ("lock" | "unlock") => s.act(id, tx),
                _ => {}
            }
            s.go_on_typing(tx);
        });
    }

    pub(in crate::canvas) fn object_menu(
        &mut self,
        project: Uuid,
        id: Uuid,
        chart: bool,
        tx: &mut Tx,
    ) {
        let Some((p, i)) = self.object_at(project, id, chart, tx) else {
            return;
        };
        if p != self.current {
            self.switch_project(p, tx);
        }
        if chart {
            if self.project().chart != Some(i)
                || (self.wording.is_none()
                    && !matches!(self.renaming, Some(Rename::AxisTitle(chart, _)) if chart == id))
            {
                self.open_object(project, id, true, tx);
            }
            self.chart_menu(project, id, format!("chart-{i}"), tx);
        } else {
            let selected = self.project().selected.clone();
            self.open_object(project, id, false, tx);
            if selected.contains(&i) {
                self.project_mut().selected = selected;
            }
            self.table_menu(i, format!("table-{i}-title"), tx);
        }
    }
}
