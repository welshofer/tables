use super::{Every, Group, How, Pivot};
use crate::canvas::{
    Project,
    layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS},
};
use std::collections::BTreeSet;

#[derive(Clone)]
pub(in crate::canvas) struct Idea {
    pub(super) title: String,
    pub(super) pivot: Pivot,
}

impl Project {
    pub(super) fn pivot_ideas(&self, i: usize) -> Vec<Idea> {
        let Some(current) = self.tables[i].pivot.as_ref() else {
            return vec![];
        };
        if !current.filter.is_empty()
            || !current.calculated.is_empty()
            || !current.cols.is_empty()
            || current.rows.len() > 1
        {
            return vec![];
        }
        let Some(source) = self.group_source(i).filter(|s| !s.t.failed) else {
            return vec![];
        };
        if source.rows().next().is_none() {
            return vec![];
        }
        let base = Pivot::suggested(&source);
        let mut comparison = current.clone();
        comparison.layout = base.layout;
        let empty = current.rows.is_empty() && current.cols.is_empty() && current.values.is_empty();
        if !empty && !comparison.same_definition(&base) {
            return vec![];
        }
        let mut first = base.clone();
        first.values.truncate(1);
        let numeric = first.values[0].how == How::Sum;
        let mut choices = vec![first.clone()];
        if numeric {
            let mut average = first.clone();
            average.values[0].how = How::Average;
            choices.push(average);
        }
        if let Some(col) = (0..source.t.cols).find(|&col| source.dates(col).next().is_some()) {
            let mut month = first.clone();
            month.rows = vec![Group {
                col,
                every: Every::Month,
                sort: Default::default(),
                top: None,
            }];
            choices.push(month);
        }
        if base.values.len() > 1 {
            choices.push(base);
        }
        if numeric {
            let mut count = first.clone();
            count.values[0].how = How::Count;
            choices.push(count);
        }
        let mut total = first;
        total.rows.clear();
        choices.push(total);
        let room = (self.free_columns() + self.tables[i].cols).min(MAX_TABLE_COLS);
        let mut ideas: Vec<Idea> = vec![];
        for mut pivot in choices {
            if 1 + pivot.values.len() as u32 > room {
                continue;
            }
            let rows = pivot.rows.first().map_or(0, |g| {
                source
                    .rows()
                    .map(|row| source.key(*g, row))
                    .collect::<BTreeSet<_>>()
                    .len()
            });
            if rows + 2 > MAX_TABLE_ROWS as usize {
                continue;
            }
            pivot.layout = current.layout;
            pivot.auto_widths = current.auto_widths.clone();
            if ideas.iter().any(|idea| idea.pivot.same_definition(&pivot)) {
                continue;
            }
            let values = pivot
                .values
                .iter()
                .map(|m| source.t.field(source.results, source.i, m.col))
                .collect::<Vec<_>>()
                .join(" and ");
            let mut title = format!("{} of {values}", pivot.values[0].how.name());
            if let Some(g) = pivot.rows.first() {
                let group = match g.every {
                    Every::Month => format!(
                        "{} (Month)",
                        source.t.field(source.results, source.i, g.col)
                    ),
                    _ => source.t.field(source.results, source.i, g.col),
                };
                title.push_str(&format!(" by {group}"));
            }
            ideas.push(Idea { title, pivot });
            if ideas.len() == 4 {
                break;
            }
        }
        ideas
    }
}
