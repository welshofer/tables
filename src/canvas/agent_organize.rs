use super::*;
use crate::canvas::{
    filters::Keep,
    rules::{Draft, Test},
};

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
                }, "required": ["column", "values"], "additionalProperties": false}}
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
    values: Vec<String>,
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
            "Nothing changed. Choose another sort or filter, or clear an existing one.".into(),
        );
    }
    if old
        .tables
        .iter()
        .zip(&next.tables)
        .any(|(a, b)| a.hidden_rows != b.hidden_rows || a.hidden_cols != b.hidden_cols)
    {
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
    Ok(out)
}
