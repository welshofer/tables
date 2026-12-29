use super::*;
use crate::canvas::{
    categories::{self, Level, MOST, SPANS, Show},
    filters::Keep,
    rules::{Draft, Test},
};

/// The most groups one read tells about.
const GROUPS: usize = 200;

pub(super) fn tools() -> Vec<Json> {
    vec![
        mcp::tool(
            "sort_table",
            "Sort complete visible data rows by several columns, first key first. Headers, footers, a closing row of totals and hidden rows stay in place by themselves. Empty by clears the saved sort without restoring an earlier order. One undo step.",
            false,
            &["table", "by"],
            json!({
                "table": {"type": "string"},
                "by": {"type": "array", "items": {"type": "object", "properties": {
                    "column": {"type": "string", "description": "Column heading or letter. Use column:B if a heading conflicts with a letter."},
                    "descending": {"type": "boolean", "description": "Default: false, ascending."}
                }, "required": ["column"], "additionalProperties": false}}
            }),
        ),
        mcp::tool(
            "filter_table",
            "Replace the table’s filters; all tests must pass. Use displayed values or the app’s text, number and date rules. Empty filters clears them; manual hides stay, and a footer is always shown. Cell addresses and inputs do not change. One undo step.",
            false,
            &["table", "filters"],
            json!({
                "table": {"type": "string"},
                "filters": {"type": "array", "items": {"type": "object", "properties": {
                    "column": {"type": "string", "description": "Column heading or letter. Use column:B if a heading conflicts with a letter."},
                    "test": {"enum": Test::ALL.map(|(test, _)| test), "description": "Omit for displayed values. Between and Outside need two values; Empty, Filled, Today, ThisWeek, ThisMonth and ThisYear need none; LastDays, Top and Bottom need a positive whole count; other tests one."},
                    "values": {"type": "array", "items": {"type": "string"}, "maxItems": 100, "description": "Displayed choices, or comparison inputs such as 100, $5 or 2026-03-01."}
                }, "required": ["column"], "additionalProperties": false}}
            }),
        ),
        mcp::tool(
            "group_table",
            "Set a table’s categories: its rows are kept together by the values of up to three columns, with a summary row above each group. Rows move to their groups for good, as when sorted, and formulas follow. Summary rows are no rows of the table and have no address. Fields that are left out stay as they are. Empty by removes the categories. One undo step.",
            false,
            &["table"],
            json!({
                "table": {"type": "string"},
                "by": {"type": "array", "maxItems": MOST, "description": "The columns to group by, the outermost first.", "items": {"type": "object", "properties": {
                    "column": {"type": "string", "description": "Column heading or letter. Use column:B if a heading conflicts with a letter."},
                    "every": {"enum": SPANS, "description": "How much time a group of dates covers. Default: what suits the dates."},
                    "descending": {"type": "boolean", "description": "Default: false, ascending. Blank values are always last."},
                    "summaries": {"type": "object", "additionalProperties": {"enum": Show::ALL}, "description": "What the summary rows show, by column heading or letter, such as {\"Amount\":\"subtotal\"}. Default: what they show already, or subtotals of currency."}
                }, "required": ["column"], "additionalProperties": false}},
                "on": {"type": "boolean", "description": "false turns the categories off without forgetting them."},
                "collapsed": {"type": "array", "items": {"type": "array", "items": {"type": "string"}}, "description": "The groups to collapse, each by its names from the outermost on, such as [\"Online\",\"March 2026\"]. All others are expanded."}
            }),
        ),
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sort {
    table: String,
    by: Vec<Key>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    column: String,
    #[serde(default)]
    descending: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filters {
    table: String,
    filters: Vec<Condition>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Condition {
    column: String,
    #[serde(default, deserialize_with = "given")]
    test: Option<Test>,
    #[serde(default)]
    values: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Grouping {
    table: String,
    by: Option<Vec<Category>>,
    on: Option<bool>,
    collapsed: Option<Vec<Vec<String>>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Category {
    column: String,
    #[serde(default, deserialize_with = "given")]
    every: Option<Every>,
    #[serde(default)]
    descending: bool,
    summaries: Option<BTreeMap<String, Show>>,
}

fn given<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

pub(super) fn col(
    project: &Project,
    i: usize,
    name: &str,
    seen: &mut Vec<u32>,
) -> Result<u32, String> {
    let c = column(project, i, name)?;
    if seen.contains(&c) {
        return Err("Give each column only once; A and a are the same column.".into());
    }
    seen.push(c);
    Ok(c)
}

fn preview(s: &Canvas, table: &str, tx: &Tx) -> Result<(usize, usize, Project), String> {
    let (p, i) = find(s, table)?;
    free(s, p, tx)?;
    let old = &s.projects[p];
    if old.tables[i].pivot.is_some() {
        return Err("A pivot table’s order and rows follow its fields.".into());
    }
    let mut next = Project::bare(old.id, old.name.clone(), old.tables.clone());
    next.charts = old.charts.clone();
    (next.active, next.far, next.selected, next.chart) =
        (old.active, old.far, old.selected.clone(), old.chart);
    next.keep_heading(old.by_heading());
    next.results.at(old.results.moment(), &next.tables);
    Ok((p, i, next))
}

pub(super) fn sort(s: &mut Canvas, a: Sort, who: &str, tx: &mut Tx) -> Reply {
    let (p, i, mut next) = preview(s, &a.table, tx)?;
    if !a.by.is_empty() && s.projects[p].google.is_some() && next.tables[i].sheet_id.is_some() {
        return Err("Sort a linked table in Google Sheets so every cell moves together.".into());
    }
    let verb = if a.by.is_empty() {
        "cleared sorting on"
    } else {
        "sorted"
    };
    let mut seen = vec![];
    let keys =
        a.by.iter()
            .map(|key| Ok((col(&next, i, &key.column, &mut seen)?, key.descending)))
            .collect::<Result<Vec<_>, String>>()?;
    next.tables[i].sort = keys;
    if !next.tables[i].sort.is_empty() {
        let old = (next.active, next.far);
        (next.active, next.far) = ((i, next.tables[i].first_cell()), None);
        let result = next.sort_table();
        (next.active, next.far) = old;
        result.map_err(String::from)?;
    }
    next.refresh_filters();
    apply(s, p, i, next, who, verb, tx)
}

pub(super) fn filter(s: &mut Canvas, a: Filters, who: &str, tx: &mut Tx) -> Reply {
    let (p, i, mut next) = preview(s, &a.table, tx)?;
    let verb = if a.filters.is_empty() {
        "cleared filters on"
    } else {
        "filtered"
    };
    let mut seen = vec![];
    let conditions = a
        .filters
        .into_iter()
        .map(|c| {
            let col = col(&next, i, &c.column, &mut seen)?;
            if c.values.len() > 100 {
                return Err("Give at most 100 values for a column.".into());
            }
            let keep = match c.test {
                Some(test) => {
                    if c.values.len() != test.values() {
                        return Err(format!(
                            "This test needs {} comparison values.",
                            test.values()
                        ));
                    }
                    let (test, values) = Draft::of(test, &c.values).read().map_err(String::from)?;
                    Keep::Rule(test, values)
                }
                None => Keep::Values(c.values.into_iter().collect()),
            };
            Ok((col, keep))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let (old, headed) = ((next.active, next.far), next.by_heading());
    let columns = next.active.0 == i && next.whole_columns();
    next.clear_filter(i);
    for (col, keep) in conditions {
        next.keep_rows(i, col, Some(keep));
    }
    (next.active, next.far) = old;
    if columns {
        next.active.1.row = next.tables[i].first_row();
    }
    next.keep_heading(headed);
    next.refresh_filters();
    apply(s, p, i, next, who, verb, tx)
}

/// A category as an agent wants it, or as it is where nothing else is said.
fn level(next: &Project, i: usize, a: Category, seen: &mut Vec<u32>) -> Result<Level, String> {
    let c = col(next, i, &a.column, seen)?;
    let known = next.category_of(i, c);
    let known = known.map(|n| next.tables[i].categories.levels[n].clone());
    let mut level = known.unwrap_or_else(|| next.usual_level(i, c));
    level.descending = a.descending;
    if let Some(every) = a.every {
        if !SPANS.contains(&every) {
            return Err("Group dates by day, week, month, quarter or year.".into());
        }
        if !next.has_dates(i, c) {
            return Err(format!("There are no dates in “{}” to group.", a.column));
        }
        level.every = every;
    }
    if let Some(summaries) = a.summaries {
        let sums = summaries.into_iter();
        let sums = sums.map(|(name, show)| Ok((column(next, i, &name)?, show)));
        level.sums = sums.collect::<Result<_, String>>()?;
    }
    Ok(level)
}

pub(super) fn group(s: &mut Canvas, a: Grouping, who: &str, tx: &mut Tx) -> Reply {
    let (p, i, mut next) = preview(s, &a.table, tx)?;
    let before = next.tables[i].categories.clone();
    let (mut seen, given) = (vec![], a.by.is_some());
    let levels = match a.by {
        Some(by) => by
            .into_iter()
            .map(|a| level(&next, i, a, &mut seen))
            .collect::<Result<Vec<_>, String>>()?,
        None if before.levels.is_empty() => {
            return Err("This table has no categories. Give the columns to group by.".into());
        }
        None => before.levels.clone(),
    };
    let verb = match levels.is_empty() {
        true => "removed the categories of",
        false => "grouped the rows of",
    };
    next.categorize(i, |c| {
        let same = |(a, b): &(&Level, &Level)| (a.col, a.every) == (b.col, b.every);
        let kept = levels.iter().zip(&before.levels).take_while(same).count();
        c.regrouped(kept);
        c.levels = levels;
        c.off = a.on.map_or(before.off && !given, |on| !on);
    })?;
    // The preview knows nothing of the link.
    if s.projects[p].google.is_some() && !next.shifts.is_empty() {
        return Err(categories::LINKED.into());
    }
    if let Some(names) = a.collapsed {
        collapse(&mut next, i, &names)?;
    }
    apply(s, p, i, next, who, verb, tx)
}

/// Collapses the groups with these names and expands all others.
fn collapse(next: &mut Project, i: usize, wanted: &[Vec<String>]) -> Result<(), String> {
    let t = &next.tables[i];
    if !t.categories.on() && !wanted.is_empty() {
        return Err("Turn the categories on to collapse groups.".into());
    }
    let named = t.group_names();
    let paths = wanted.iter().map(|wanted| {
        let same = |names: &Vec<&str>| {
            let pairs = names.iter().zip(wanted);
            names.len() == wanted.len() && pairs.into_iter().all(|(a, b)| names::same(a, b))
        };
        let found = named.iter().find(|(names, _)| same(names));
        found.map(|(_, group)| group.path.clone()).ok_or_else(|| {
            let some = named
                .iter()
                .take(20)
                .map(|(names, _)| json!(names).to_string());
            let some = some.collect::<Vec<_>>().join(", ");
            format!("There is no group {}. Choose from {some}.", json!(wanted))
        })
    });
    let paths = paths.collect::<Result<Vec<_>, String>>()?;
    next.collapse(i, false, |_| true);
    next.collapse(i, true, |group| paths.contains(&group.path));
    Ok(())
}

/// How a table groups its rows, and the groups that some of its rows are in.
pub(super) fn categories(project: &Project, i: usize, rows: Rect) -> Option<Json> {
    let t = &project.tables[i];
    if t.categories.levels.is_empty() || t.pivot.is_some() {
        return None;
    }
    let by = t.categories.levels.iter().map(|level| {
        let sums = level.sums.iter();
        let sums: Map<_, _> = sums.map(|(c, show)| (col_name(*c), json!(show))).collect();
        let mut out = json!({
            "column": col_name(level.col),
            "heading": t.field(&project.results, i, level.col),
            "descending": level.descending,
            "summaries": sums,
        });
        if project.has_dates(i, level.col) {
            out["every"] = json!(level.every);
        }
        out
    });
    let mut out = json!({"on": !t.categories.off, "by": by.collect::<Vec<_>>()});
    let groups = t.group_names();
    let inside = |(_, group): &&(Vec<&str>, &categories::Group)| {
        group.rows.start <= rows.max.row && group.rows.end > rows.min.row
    };
    let groups: Vec<_> = groups.iter().filter(inside).collect();
    let told = groups.iter().take(GROUPS).map(|(names, group)| {
        let sums = group.sums.iter();
        let sums: Map<_, _> = sums
            .map(|(c, sum)| (col_name(*c), json!(sum.shown)))
            .collect();
        json!({
            "name": names,
            "rows": format!("{}:{}", group.rows.start + 1, group.rows.end),
            "count": group.count,
            "collapsed": group.collapsed,
            "summaries": sums,
        })
    });
    out["groups"] = told.collect();
    if groups.len() > GROUPS {
        out["more_groups"] = json!(groups.len() - GROUPS);
    }
    Some(out)
}

fn apply(
    s: &mut Canvas,
    p: usize,
    i: usize,
    next: Project,
    who: &str,
    verb: &str,
    tx: &mut Tx,
) -> Reply {
    let old = &s.projects[p];
    if old.tables[i].same(&next.tables[i]) {
        return Err(
            "Nothing changed. Choose another order, filter or category, or clear one.".into(),
        );
    }
    if old.tables.iter().zip(&next.tables).any(|(a, b)| {
        // Hidden rows go to their groups like the others.
        a.hidden_rows.len() != b.hidden_rows.len() || a.hidden_cols != b.hidden_cols
    }) {
        return Err("Show manually hidden cells before applying this sort or filter.".into());
    }
    let before = s.project().active;
    s.record();
    let project = &mut s.projects[p];
    project.moves.extend(next.moves);
    project.tables = next.tables;
    project.charts = next.charts;
    project.results = next.results;
    (project.active, project.far, project.headed) = (next.active, next.far, next.headed);
    (project.selected, project.chart) = (next.selected, next.chart);
    project.refresh();
    let name = project.tables[i].name.clone();
    done(s, format!("{who} {verb} the table “{name}”."), before, tx);
    let mut out = report(s, p, i, None, &[]);
    let t = &s.projects[p].tables[i];
    out["visible_rows"] = json!(t.visible_rows().map(|r| r + 1).collect::<Vec<_>>());
    out["by"] = json!(
        t.sort
            .iter()
            .map(|(col, down)| json!({"column": col_name(*col), "descending": down}))
            .collect::<Vec<_>>()
    );
    out["filter"] = json!(t.filter);
    if let Some(categories) = categories(&s.projects[p], i, all(t)) {
        out["categories"] = categories;
    }
    Ok(out)
}
