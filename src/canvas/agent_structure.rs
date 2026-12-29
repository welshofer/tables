use super::*;
use crate::engine::Splice;

pub(super) fn tools() -> Vec<Json> {
    ["edit_rows", "edit_columns"].into_iter().map(|name| mcp::tool(
        name,
        "Insert, delete, hide or show whole rows or columns as one undo step. References follow edits. Deleting headers or a footer requires range header or footer, not a numbered range. Show removes only manual hides; filters stay.",
        false, &["table", "range", "action"], json!({
            "table": {"type": "string", "description": "Table id or name."},
            "range": {"type": "string", "description": "Rows such as 3:5, columns such as B:C, or header or footer (rows only)."},
            "action": {"enum": ["insert_before", "insert_after", "delete", "hide", "show"]}
        })
    )).collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    table: String,
    range: String,
    action: String,
}

fn range(t: &Table, name: &str, cols: bool) -> Result<Rect, String> {
    let mut r = all(t);
    if names::same(name, "header") {
        if (cols && !t.header_col) || (!cols && !t.sheet.header) {
            return Err("This table has no such header.".into());
        }
        if cols {
            r.max.col = 0;
        } else {
            r.max.row = 0;
        }
    } else if names::same(name, "footer") {
        if cols || !t.footer {
            return Err("This table has no footer row.".into());
        }
        r.min.row = t.rows - 1;
    } else {
        let address =
            parse::address(name.trim()).ok_or("Use rows such as 3:5 or columns such as B:C.")?;
        let corners = [address.start, address.end.unwrap_or(address.start)];
        if corners.into_iter().any(|a| {
            if cols {
                a.row.is_some() || a.col.is_none()
            } else {
                a.col.is_some() || a.row.is_none()
            }
        }) {
            return Err("Give only row numbers or only column letters, not cell addresses.".into());
        }
        r = exact(t, name)?;
    }
    Ok(r)
}

fn selected<R>(p: &mut Project, i: usize, r: Rect, f: impl FnOnce(&mut Project) -> R) -> R {
    let old = (
        p.active,
        p.far,
        p.headed.take(),
        p.selected.clone(),
        p.chart,
    );
    (p.active, p.far) = ((i, r.min), Some(r.max));
    p.selected.clear();
    p.chart = None;
    let result = f(p);
    (p.active, p.far, p.headed, p.selected, p.chart) = old;
    result
}

pub(super) fn call(s: &mut Canvas, tool: &str, a: Args, who: &str, tx: &mut Tx) -> Reply {
    let (p, i) = find(s, &a.table)?;
    free(s, p, tx)?;
    let cols = tool == "edit_columns";
    let t = &s.projects[p].tables[i];
    let r = range(t, &a.range, cols)?;
    let changes_cells = matches!(
        a.action.as_str(),
        "insert_before" | "insert_after" | "delete"
    );
    if t.pivot.is_some() {
        return Err("A pivot table’s rows and columns follow its source.".into());
    }
    if changes_cells && s.projects[p].google.is_some() && t.sheet_id.is_some() {
        return Err("Change rows and columns in Google Sheets for a linked table.".into());
    }
    if a.action == "delete" {
        if !names::same(&a.range, "header")
            && ((cols && t.header_col && r.min.col == 0)
                || (!cols && t.sheet.header && r.min.row == 0))
        {
            return Err("Use range “header” to delete a header.".into());
        }
        if !cols && t.footer && r.max.row == t.rows - 1 && !names::same(&a.range, "footer") {
            return Err("Use range “footer” to delete the footer.".into());
        }
        if !cols && t.footer && r.max.row != t.rows - 1 && t.rows - r.rows() < 2 {
            return Err("Keep at least two rows while the table has a footer.".into());
        }
    }
    let command = match (cols, a.action.as_str()) {
        (false, "insert_before") => "row-above",
        (false, "insert_after") => "row-below",
        (true, "insert_before") => "col-left",
        (true, "insert_after") => "col-right",
        (false, "delete") => "delete-rows",
        (true, "delete") => "delete-cols",
        (_, "hide" | "show") => "",
        _ => return Err("Choose insert_before, insert_after, delete, hide or show.".into()),
    };
    let edit: Option<Splice> = if changes_cells {
        selected(&mut s.projects[p], i, r, |p| {
            p.restructuring_range(command, r)
        })
        .map_err(String::from)?
    } else {
        let t = &s.projects[p].tables[i];
        let (from, to, hidden) = if cols {
            (r.min.col, r.max.col, &t.hidden_cols)
        } else {
            (r.min.row, r.max.row, &t.hidden_rows)
        };
        let changed = (from..=to).any(|n| hidden.contains(&n) == (a.action == "show"));
        if !changed {
            return Err("Nothing changed. Choose a different range or action.".into());
        }
        if a.action == "hide" && !t.can_hide_range(cols, r) {
            return Err("Leave at least one visible row and column.".into());
        }
        None
    };
    let t = &s.projects[p].tables[i];
    // A merged cell keeps its content for as long as a part of it is left.
    let gone = |at: Pos| r.contains(at) && r.contains(t.area(at).max);
    let deleted_count = if a.action == "delete" {
        t.sheet.cells().keys().filter(|at| gone(**at)).count()
    } else {
        0
    };
    let deleted: Vec<_> = if a.action == "delete" {
        t.sheet
            .cells()
            .iter()
            .filter(|(at, _)| gone(**at))
            .take(REPORT_LIMIT)
            .map(|(at, c)| {
                (
                    at.to_string(),
                    json!({"input": c.input.as_ref(), "value": s.projects[p].results.display(i, *at)}),
                )
            })
            .collect()
    } else {
        vec![]
    };
    let before = s.project().active;
    s.record();
    let project = &mut s.projects[p];
    let kept = command == "delete-rows" && selected(project, i, r, |p| p.whole_body(r));
    if changes_cells {
        selected(project, i, r, |p| {
            let header = p.tables[i].sheet.header;
            if !cols && a.action == "delete" && names::same(&a.range, "header") {
                p.tables[i].sheet.header = false;
            }
            let done = p.change_structure_range(command, r);
            if done.is_err() {
                p.tables[i].sheet.header = header;
            }
            done
        })
        .map_err(String::from)?;
    } else if a.action == "hide" {
        selected(project, i, r, |p| p.hide_range(cols, r));
    } else {
        let which = if cols {
            r.min.col..r.max.col + 1
        } else {
            r.min.row..r.max.row + 1
        };
        project.tables[i].show_range(cols, which);
        project.recalculate();
    }
    project.following(|p| reconcile(p, i, edit.as_slice()));
    let name = project.tables[i].name.clone();
    let verb = match a.action.as_str() {
        "delete" => "deleted",
        "hide" => "hid",
        "show" => "showed",
        _ => "inserted",
    };
    done(
        s,
        format!(
            "{who} {verb} {} {} in “{name}”.",
            if cols { "columns" } else { "rows" },
            a.range
        ),
        before,
        tx,
    );
    let mut out = report(s, p, i, None, &[]);
    out["action"] = json!(a.action);
    out["range"] = json!(a.range);
    if kept {
        out["note"] =
            json!("One empty row with the shared formulas stays, so that the totals keep working.");
    }
    if !deleted.is_empty() {
        out["deleted"] = json!(
            deleted
                .iter()
                .take(REPORT_LIMIT)
                .cloned()
                .collect::<Map<_, _>>()
        );
        if deleted_count > REPORT_LIMIT {
            out["more_deleted"] = json!(deleted_count - REPORT_LIMIT);
        }
    }
    Ok(out)
}

/// Deletes some rows or columns for a script. However many there are, it calculates once.
#[cfg(target_os = "macos")]
pub(in crate::canvas) fn delete(
    p: &mut Project,
    i: usize,
    cols: bool,
    gone: &BTreeSet<u32>,
) -> Result<(), &'static str> {
    let t = &p.tables[i];
    let (whole, length) = (all(t), if cols { t.cols } else { t.rows });
    let left = length - gone.len() as u32;
    if left == 0 {
        return Err("A table needs at least one row and one column.");
    }
    if left == 1 && !cols && t.is_footer(length - 1) && !gone.contains(&(length - 1)) {
        return Err("Keep at least two rows while the table has a footer.");
    }
    let mut runs: Vec<(u32, u32)> = vec![];
    for &n in gone {
        match runs.last_mut().filter(|(_, last)| *last + 1 == n) {
            Some((_, last)) => *last = n,
            None => runs.push((n, n)),
        }
    }
    let edits = selected(p, i, whole, |p| {
        // From the last to the first, so that the others keep their numbers until it is their turn.
        let edits = runs.into_iter().rev().map(|(first, last)| {
            let mut r = whole;
            if cols {
                (r.min.col, r.max.col) = (first, last);
                p.restructuring_range("delete-cols", r)
            } else {
                (r.min.row, r.max.row) = (first, last);
                p.restructuring_range("delete-rows", r)
            }
        });
        let edits = edits.filter_map(Result::transpose);
        let edits = edits.collect::<Result<Vec<_>, _>>()?;
        let t = &p.tables[i];
        let [first, last] = [0, length - 1].map(|n| !gone.contains(&n));
        let on = match cols {
            true => [t.sheet.header, t.header_col && first, t.footer],
            false => [t.sheet.header && first, t.header_col, t.footer && last],
        };
        let size = if cols { (left, t.rows) } else { (t.cols, left) };
        t.keeps_parts(&edits, on, size.1)?;
        p.splice_all(&edits);
        let t = &mut p.tables[i];
        [t.sheet.header, t.header_col, t.footer] = on;
        (t.cols, t.rows) = size;
        p.far = None;
        p.recalculate();
        Ok(edits)
    })?;
    reconcile(p, i, &edits);
    Ok(())
}

/// Keeps the same cells selected after a change of rows or columns, as far as they are there.
fn reconcile(p: &mut Project, target: usize, edits: &[Splice]) {
    let (i, at) = p.active;
    let far = p.far.unwrap_or(at);
    let forward = [at.col <= far.col, at.row <= far.row];
    let t = &p.tables[i];
    if i != target && t.visible(t.clamp(at)) {
        p.active.1 = t.clamp(at);
        p.far = p.far.map(|far| t.clamp(far));
        return;
    }
    let mut r = Rect::new(at, far);
    for &e in edits.iter().filter(|_| i == target) {
        let address = parse::address(&format!("{}:{}", r.min, r.max)).expect("cell addresses");
        r = address.spliced(e).map(|r| r.rect()).unwrap_or_else(|| {
            let mut next = at;
            if e.cols {
                next.col = e.at;
            } else {
                next.row = e.at;
            }
            Rect::cell(next)
        });
    }
    r = Rect::new(t.clamp(r.min), t.clamp(r.max));
    let mut columns = t
        .visible_cols()
        .filter(|c| (r.min.col..=r.max.col).contains(c));
    let mut rows = t
        .visible_rows()
        .filter(|row| (r.min.row..=r.max.row).contains(row));
    if let (Some(left), Some(top)) = (columns.next(), rows.next()) {
        let right = columns.next_back().unwrap_or(left);
        let bottom = rows.next_back().unwrap_or(top);
        p.active.1 = Pos::new(
            if forward[0] { left } else { right },
            if forward[1] { top } else { bottom },
        );
        p.far = p.far.map(|_| {
            Pos::new(
                if forward[0] { right } else { left },
                if forward[1] { bottom } else { top },
            )
        });
    } else {
        let mut next = t.clamp(at);
        if !t.col_visible(next.col) {
            next.col = t.first_col();
        }
        if !t.row_visible(next.row) {
            next.row = t.first_row();
        }
        p.active.1 = next;
        p.far = None;
    }
}
