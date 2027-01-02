//! Assemble checked workbook parts without changing the workspace.

mod local;

use super::xlsx_parts::{
    BAD, Read, comments, input, integer, part, position, relationships, required, rich, text,
    value, yes,
};
use super::{Project, Table, layout, names, xlsx, xlsx::Report, xml, zipped};
use crate::engine::{Cell, Format, Pos, Rect, Sheet, Style, Value, functions, parse::Expr};
use std::collections::{BTreeMap, BTreeSet};

const LARGE: &str = "A table holds up to 100 columns and 2,000 rows.";
const REFRESH: &str = "Some formulas have no saved value and can’t be checked here. Recalculate and save the workbook in Excel first.";
// Keep the complete list of affected addresses small enough to review.
const MAX_MISSING: usize = 2_000;

/// Excel's mark for a name that `LET` gives.
const NAMED: &str = "_XLPM.";

fn formula(raw: &str, titles: &[(String, String)]) -> Option<String> {
    if raw.encode_utf16().count() > 8192 {
        return None;
    }
    let mut out = String::from("=");
    let (mut quote, mut marks) = (None, 0);
    for c in raw.chars() {
        match (quote, c) {
            (Some(q), c) if q == c => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '!') => {
                out += "::";
                marks += 1;
                continue;
            }
            _ => {}
        }
        out.push(c);
    }
    if quote.is_some() {
        return None;
    }
    let refs = names::references(&out);
    if refs.iter().filter(|r| r.name.is_some()).count() != marks
        || refs.iter().any(|r| {
            r.name
                .as_ref()
                .is_some_and(|n| !titles.iter().any(|(old, _)| names::same(old, n)))
        })
    {
        return None;
    }
    out = names::renamed(&out, titles);
    let masked = names::masked(&out);
    let (tokens, _) = crate::engine::parse::tokenize(&masked);
    for (i, t) in tokens.iter().enumerate().rev() {
        if let crate::engine::parse::Tok::Name(name) = &t.tok {
            if name.starts_with(NAMED) {
                out.replace_range(t.span.start..t.span.start + NAMED.len(), "");
                continue;
            }
            if !tokens
                .get(i + 1)
                .is_some_and(|t| matches!(t.tok, crate::engine::parse::Tok::Open))
            {
                continue;
            }
            let plain = name
                .trim_start_matches("_XLFN.")
                .trim_start_matches("_XLWS.");
            if plain != name {
                out.replace_range(t.span.clone(), plain);
            }
        }
    }
    Some(out)
}
fn supported(e: &Expr, known: &[String]) -> bool {
    match e {
        Expr::Name(n) => known.iter().any(|k| k == n),
        Expr::Call(n, a) if n == "LET" => {
            let Some((last, pairs)) = a.split_last() else {
                return false;
            };
            if a.len() > 255 {
                return false;
            }
            let mut known = known.to_vec();
            for pair in pairs.chunks(2) {
                let [Expr::Name(n), value] = pair else {
                    return false;
                };
                if !supported(value, &known) {
                    return false;
                }
                known.push(n.clone());
            }
            supported(last, &known)
        }
        Expr::Call(n, a) => functions::find(n).is_some_and(|f| {
            let most = f
                .args
                .split(',')
                .filter(|s| !s.is_empty() && !s.contains('…'))
                .count();
            a.len() <= 255
                && (f.args.contains('…') || a.len() <= most)
                && !matches!(
                    f.name,
                    "COLUMN"
                        | "DURATION"
                        | "FORMULATEXT"
                        | "SPARK"
                        | "TEXTBETWEEN"
                        | "REGEXMATCH"
                        | "REGEXEXTRACT"
                        | "REGEXREPLACE"
                )
                && a.iter().all(|e| supported(e, known))
        }),
        Expr::Binary(_, a, b) => supported(a, known) && supported(b, known),
        Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => supported(a, known),
        Expr::Apply(..) | Expr::Cached(..) => false,
        _ => true,
    }
}
fn merged(root: &xml::Element) -> Vec<Rect> {
    let cells = root.first("mergeCells").into_iter();
    let areas = cells.flat_map(|e| e.all("mergeCell")).filter_map(|e| {
        let (a, b) = e.attr("ref")?.split_once(':')?;
        Some(Rect::new(position(a).ok()?, position(b).ok()?))
    });
    let begins = |area: &Rect| {
        area.min.col < layout::MAX_TABLE_COLS && area.min.row < layout::MAX_TABLE_ROWS
    };
    areas.filter(begins).collect()
}

fn sheet_view(root: &xml::Element, t: &mut Table) {
    let Some(view) = root.first("sheetViews").and_then(|views| {
        views
            .all("sheetView")
            .find(|v| matches!(v.attr("workbookViewId"), None | Some("0")))
    }) else {
        return;
    };
    t.gridlines = !matches!(view.attr("showGridLines"), Some("0" | "false"));
    if let Some(pane) = view.first("pane")
        && matches!(pane.attr("state"), Some("frozen" | "frozenSplit"))
    {
        // Only a single frozen row or column has a counterpart on the canvas.
        let one = |axis| pane.attr(axis).is_some_and(|n| n.parse::<f64>() == Ok(1.0));
        t.freeze_col = one("xSplit");
        t.freeze_row = one("ySplit");
    }
}

fn dimension(raw: Option<&str>) -> Read<Option<f32>> {
    let size = raw.map(|s| s.parse::<f32>().map_err(|_| BAD)).transpose()?;
    if size.is_some_and(|n| !n.is_finite() || n < 0.0) {
        return Err(BAD);
    }
    Ok(size)
}

/// What a formula fills besides its own cell, as it was saved.
type Filled = BTreeMap<Pos, (Rect, Vec<(Pos, Value)>)>;

struct Worksheet {
    table: Table,
    caches: BTreeMap<Pos, Option<Value>>,
    checked: BTreeSet<Pos>,
    filled: Filled,
    /// How many columns its merged titles go over.
    wide: u32,
}

fn read_menus(
    checks: &xml::Element,
    t: &mut Table,
    default: Style,
    calculated: &BTreeSet<Pos>,
    report: &mut Report,
) {
    let mut remaining = layout::MAX_TABLE_COLS * layout::MAX_TABLE_ROWS;
    let mut ranges = xlsx::MAX_LIST_RANGES;
    let mut read = |check: &xml::Element| {
        if yes(check.attr("showErrorMessage")) || yes(check.attr("showDropDown")) {
            return None;
        }
        // A single list can cover several separate areas. Check all before changing any cell.
        let mut areas = Vec::new();
        for target in check.attr("sqref")?.split_ascii_whitespace() {
            ranges = ranges.checked_sub(1)?;
            let (a, b) = target.split_once(':').unwrap_or((target, target));
            let area = Rect::new(position(a).ok()?, position(b).ok()?);
            if area.max.col >= layout::MAX_TABLE_COLS || area.max.row >= layout::MAX_TABLE_ROWS {
                return None;
            }
            // A finite list can include empty cells that Excel wrote after the last value.
            if (area.max.col >= t.cols || area.max.row >= t.rows)
                && t.sheet.cell(area.max).is_none()
            {
                return None;
            }
            remaining = remaining.checked_sub(area.rows() * area.cols())?;
            if t.merges.touching(area).next().is_some() {
                return None;
            }
            areas.push(area);
        }
        let raw = check.first("formula1")?.text();
        let words = raw.strip_prefix('"')?.strip_suffix('"')?;
        if areas.is_empty() || words.contains(['\r', '\n']) {
            return None;
        }
        for at in areas.iter().flat_map(Rect::iter) {
            let cell = t.sheet.cell(at);
            let style = cell.map_or(default, |c| c.style);
            if !style.format.is_general()
                || calculated.contains(&at)
                || cell.is_some_and(|c| !c.input.is_empty() && !xlsx::plain_choice(&c.input))
            {
                return None;
            }
        }
        let list = report.menu(&words.replace(',', "\n"))?;
        for at in areas.iter().flat_map(Rect::iter) {
            let mut cell = t.sheet.cell(at).cloned().unwrap_or_else(|| Cell {
                style: default,
                ..Default::default()
            });
            cell.style.format = Format::Menu(list);
            t.sheet.put(at, cell);
        }
        for area in areas {
            t.cols = t.cols.max(area.max.col + 1);
            t.rows = t.rows.max(area.max.row + 1);
        }
        Some(())
    };
    let checks = checks
        .all("dataValidation")
        .filter(|c| c.attr("type") == Some("list"));
    let mut omitted = 0;
    for (i, check) in checks.enumerate() {
        if i >= xlsx::MAX_LIST_RANGES || read(check).is_none() {
            omitted += 1;
        }
    }
    report.omit("Excel lists", omitted);
}

fn table(
    root: &xml::Element,
    i: usize,
    titles: &[(String, String)],
    styles: &[Style],
    strings: &[String],
    later: bool,
    report: &mut Report,
) -> Read<Worksheet> {
    let (original, name) = &titles[i];
    let mut t = Table::new(name, Sheet::default());
    t.sheet.header = false;
    sheet_view(root, &mut t);
    let default_height = dimension(
        root.first("sheetFormatPr")
            .and_then(|e| e.attr("defaultRowHeight")),
    )?
    .unwrap_or(super::view::CELL_H);
    let mut cells = vec![];
    let mut next_row = 0;
    for row in root
        .first("sheetData")
        .into_iter()
        .flat_map(|e| e.all("row"))
    {
        super::opening::check()?;
        let r = integer(row, "r", next_row + 1)?.checked_sub(1).ok_or(BAD)?;
        if r >= 1_048_576 {
            return Err(BAD);
        }
        next_row = r + 1;
        if r < layout::MAX_TABLE_ROWS {
            if yes(row.attr("hidden")) {
                t.hidden_rows.insert(r);
            }
            // Our exporter writes the default height too. Those rows must still fit their text.
            if yes(row.attr("customHeight"))
                && let Some(h) = dimension(row.attr("ht"))?
                && h > 0.0
                && h != default_height
            {
                t.heights.insert(r, h);
            }
        }
        let mut col = 0;
        for cell in row.all("c") {
            let at = cell.attr("r").map_or(Ok(Pos::new(col, r)), position)?;
            if at.row != r {
                return Err(BAD);
            }
            col = at.col + 1;
            cells.push((at, cell));
        }
    }
    let mut shared = BTreeMap::new();
    let checks = root.first("dataValidations");
    let mut calculated = BTreeSet::new();
    for &(at, cell) in &cells {
        if let Some(f) = cell
            .first("f")
            .filter(|f| f.attr("t") == Some("shared") && !f.text().is_empty())
        {
            let id = required(f, "si")?.to_owned();
            if shared
                .insert(id, (at, formula(&f.text(), titles)))
                .is_some()
            {
                return Err(BAD);
            }
        }
    }
    let (mut cols, mut rows, mut wide) = (0, 0, 0);
    let (mut seen, mut caches) = (BTreeSet::new(), BTreeMap::new());
    let (mut filled, mut values) = (Filled::new(), BTreeMap::new());
    let fills = cells.iter().any(|(_, cell)| {
        let f = cell.first("f").filter(|f| f.attr("t") == Some("array"));
        f.and_then(|f| f.attr("ref"))
            .is_some_and(|area| area.contains(':'))
    });
    for &(at, e) in &cells {
        super::opening::check()?;
        if !seen.insert(at) {
            return Err(BAD);
        }
        let mut style = *styles.get(integer(e, "s", 0)? as usize).ok_or(BAD)?;
        if e.attr("t") == Some("d") {
            style.format = crate::engine::Format::Date;
        }
        let mut cached = value(e, strings, style, later)?;
        let f = e.first("f");
        if f.is_some() && cached == Some(Value::Empty) {
            // A numeric <v/> is missing, but a cached empty string is a result.
            cached = None;
        }
        if at.col >= layout::MAX_TABLE_COLS || at.row >= layout::MAX_TABLE_ROWS {
            if f.is_some() || cached.as_ref().is_some_and(|v| *v != Value::Empty) {
                return Err(LARGE);
            }
            continue;
        }
        let mut typed = cached.as_ref().map(input).unwrap_or_default();
        if fills
            && f.is_none()
            && let Some(value) = cached.as_ref().filter(|v| **v != Value::Empty)
        {
            values.insert(at, value.clone());
        }
        if let Some(f) = f {
            if checks.is_some() {
                calculated.insert(at);
            }
            let local = if f.attr("t") == Some("shared") && f.text().is_empty() {
                shared.get(required(f, "si")?).and_then(|(from, body)| {
                    body.as_ref().map(|body| {
                        names::shifted(
                            body,
                            i64::from(at.col) - i64::from(from.col),
                            i64::from(at.row) - i64::from(from.row),
                        )
                    })
                })
            } else {
                formula(&f.text(), titles)
            };
            if let Some(local) = local.filter(|_| f.attr("t") != Some("dataTable")) {
                let area = f.attr("ref").filter(|_| f.attr("t") == Some("array"));
                if let Some((from, to)) = area.and_then(|area| area.split_once(':')) {
                    let area = Rect::new(position(from)?, position(to)?);
                    filled.insert(at, (area, vec![]));
                }
                typed = local;
                caches.insert(at, cached);
            } else {
                if cached.is_none() {
                    return Err(REFRESH);
                }
                report.value(original, at, "unsupported formula");
            }
        }
        if !typed.is_empty() || f.is_some() {
            (cols, rows) = (cols.max(at.col + 1), rows.max(at.row + 1));
        }

        t.sheet.put(
            at,
            Cell {
                input: typed.into(),
                style,
                note: None,
            },
        );
    }
    // The result fills these cells again. They only count for what they were. A file has all of
    // them, so an area with more cells than that is a mistake.
    let mut left = values.len();
    for (from, (area, saved)) in &mut filled {
        let others = area.cols() as usize * area.rows() as usize - 1;
        if others > left {
            *area = Rect::cell(*from);
            continue;
        }
        left -= others;
        for at in area.iter().filter(|at| at != from) {
            if let Some(value) = values.remove(&at) {
                if checks.is_some() {
                    calculated.insert(at);
                }
                saved.push((at, value));
                let style = t.sheet.style(at);
                t.sheet.put(
                    at,
                    Cell {
                        style,
                        ..Cell::default()
                    },
                );
            }
        }
    }
    let areas = merged(root);
    let most = Pos::new(layout::MAX_TABLE_COLS - 1, layout::MAX_TABLE_ROWS - 1);
    for area in areas
        .iter()
        .filter(|area| !t.sheet.input(area.min).is_empty())
    {
        // A title over all of a sheet isn't wider than what is under it.
        if area.max.col <= most.col && area.max.row <= most.row {
            (wide, rows) = (wide.max(area.max.col + 1), rows.max(area.max.row + 1));
        }
    }
    (t.cols, t.rows) = (cols.max(1), rows.max(1));
    let areas = areas.into_iter().map(|Rect { min, max }| {
        Rect::new(min, Pos::new(max.col.min(most.col), max.row.min(most.row)))
    });
    t.merges = areas.collect();
    for c in root.first("cols").into_iter().flat_map(|e| e.all("col")) {
        let lo = integer(c, "min", 0)?.checked_sub(1).ok_or(BAD)?;
        let hi = integer(c, "max", 0)?;
        if lo >= hi || hi > 16_384 {
            return Err(BAD);
        }
        let width = dimension(c.attr("width"))?;
        for col in lo..hi.min(layout::MAX_TABLE_COLS) {
            if let Some(w) = width {
                t.sheet.set_width(col, w * 7.5);
            }
            if yes(c.attr("hidden")) {
                t.hidden_cols.insert(col);
            }
        }
    }
    if let Some(checks) = checks {
        read_menus(checks, &mut t, styles[0], &calculated, report);
    }
    let checked = local::check(&t, &cells, &caches)?;
    Ok(Worksheet {
        table: t,
        caches,
        checked,
        filled,
        wide,
    })
}

fn read_notes(root: &xml::Element, table: &mut Table) -> Read<()> {
    let mut seen = BTreeSet::new();
    for note in root.first("commentList").ok_or(BAD)?.all("comment") {
        super::opening::check()?;
        let at = position(required(note, "ref")?)?;
        if !seen.insert(at) {
            return Err(BAD);
        }
        let body = text(&rich(note.first("text").ok_or(BAD)?))?;
        if body.is_empty() {
            continue;
        }
        if at.col >= layout::MAX_TABLE_COLS || at.row >= layout::MAX_TABLE_ROWS {
            return Err(LARGE);
        }
        table.cols = table.cols.max(at.col + 1);
        table.rows = table.rows.max(at.row + 1);
        table.sheet.set_note(at, Some(&body));
    }
    Ok(())
}

fn trim_borders(t: &mut Table, filled: &Filled, report: &mut Report) {
    let cells = t.sheet.cells();
    let bordered = |c: &Cell| c.style.borders.iter().any(Option::is_some);
    if !cells.values().any(bordered) {
        return;
    }
    // Border formatting alone must not turn an empty separator into another table.
    let mut rows = vec![false; t.rows as usize];
    let mut cols = vec![false; t.cols as usize];
    for (at, cell) in cells {
        if !cell.input.is_empty() || cell.note.is_some() || cell.style.fill.is_some() {
            rows[at.row as usize] = true;
            cols[at.col as usize] = true;
        }
    }
    // Spill results no longer have their own inputs, but their rows still have data.
    for (at, _) in filled.values().flat_map(|(_, saved)| saved) {
        if at.row < t.rows && at.col < t.cols {
            rows[at.row as usize] = true;
            cols[at.col as usize] = true;
        }
    }
    let omitted: Vec<_> = cells
        .iter()
        .filter_map(|(&at, cell)| {
            let keep = rows[at.row as usize]
                && cols[at.col as usize]
                && t.in_grid(at)
                && t.area(at).is_single();
            (bordered(cell) && !keep).then_some(at)
        })
        .collect();
    report.omit("Borders on hidden, merged or empty lines", omitted.len());
    for at in omitted {
        t.sheet.restyle(Rect::cell(at), |s| s.borders = [None; 4]);
    }
}

/// A snapshot awaiting a decision. No formulas run and no path is reopened
/// between checking the input and asking whether to calculate a copy.
pub(super) struct Workbook {
    tables: Vec<Table>,
    titles: Vec<(String, String)>,
    caches: Vec<BTreeMap<Pos, Option<Value>>>,
    checked: Vec<BTreeSet<Pos>>,
    fills: Vec<Filled>,
    report: Report,
    pub(super) missing: usize,
    pub(super) addresses: String,
}

#[cfg(test)]
pub(super) fn read(bytes: &[u8], name: &str) -> Read<(Project, Report)> {
    open(prepare(bytes)?, name, false)
}

pub(super) fn prepare(bytes: &[u8]) -> Read<Workbook> {
    let parts = zipped::read(bytes)?;
    let roots = relationships(&parts, "")?;
    let path = roots
        .values()
        .find(|(kind, _)| kind.ends_with("/officeDocument"))
        .ok_or(BAD)?
        .1
        .clone();
    let book = part(&parts, &path, "workbook")?;
    let links = relationships(&parts, &path)?;
    let link = |kind: &str| {
        links
            .values()
            .find(|(k, _)| k.ends_with(kind))
            .map(|(_, p)| p)
    };
    let theme = link("/theme")
        .map(|p| part(&parts, p, "theme"))
        .transpose()?;
    let mut report = Report::default();
    let styles = link("/styles")
        .map(|p| {
            part(&parts, p, "styleSheet")
                .and_then(|e| super::xlsx_looks::styles(&e, theme.as_ref(), &mut report))
        })
        .transpose()?
        .unwrap_or_else(|| {
            vec![Style {
                format: crate::engine::Format::Custom(crate::engine::pattern::Pattern::new(
                    "General",
                )),
                ..Style::default()
            }]
        });
    let strings = link("/sharedStrings")
        .map(|p| {
            part(&parts, p, "sst").and_then(|e| {
                e.all("si")
                    .map(|e| text(&rich(e)))
                    .collect::<Read<Vec<_>>>()
            })
        })
        .transpose()?
        .unwrap_or_default();
    let sheets: Vec<_> = book.first("sheets").ok_or(BAD)?.all("sheet").collect();
    if sheets.is_empty() || sheets.len() > crate::engine::refs::MAX_COLS as usize {
        return Err(BAD);
    }
    let mut titles: Vec<(String, String)> = vec![];
    for s in &sheets {
        let raw = text(required(s, "name")?)?;
        let base = raw.trim().replace(['\r', '\n'], " ");
        if base.is_empty() {
            return Err(BAD);
        }
        let local = (1..)
            .map(|n| {
                if n == 1 {
                    base.clone()
                } else {
                    format!("{base} ({n})")
                }
            })
            .find(|n| !titles.iter().any(|(_, other)| names::same(n, other)))
            .ok_or(BAD)?;
        titles.push((raw, local));
    }
    let later = book
        .first("workbookPr")
        .is_some_and(|e| yes(e.attr("date1904")));
    let (mut tables, mut caches) = (vec![], vec![]);
    let (mut fills, mut wides) = (vec![], vec![]);
    let (mut checked, mut missing, mut addresses) = (vec![], 0, vec![]);
    let mut targets = BTreeSet::new();
    let mut note_parts = BTreeSet::new();
    for (i, s) in sheets.iter().enumerate() {
        super::opening::check()?;
        let id = s
            .attrs
            .iter()
            .find(|(n, _)| n.rsplit(':').next() == Some("id"))
            .map(|(_, v)| v)
            .ok_or(BAD)?;
        let (kind, path) = links.get(id).ok_or(BAD)?;
        if !targets.insert(path) {
            return Err(BAD);
        }
        if !kind.ends_with("/worksheet") {
            return Err("This workbook contains a sheet that isn’t a table.");
        }
        let root = part(&parts, path, "worksheet")?;
        let mut sheet = table(&root, i, &titles, &styles, &strings, later, &mut report)?;
        if root.first("drawing").is_some() {
            report.sheets_missing_drawings += 1;
        }
        if let Some(notes) = comments(&parts, path)? {
            if !note_parts.insert(notes.clone()) {
                return Err(BAD);
            }
            read_notes(&part(&parts, &notes, "comments")?, &mut sheet.table)?;
        }
        if !sheet.checked.is_empty() {
            let mut cells = vec![];
            for (&at, _) in sheet.caches.iter().filter(|(_, v)| v.is_none()) {
                missing += 1;
                if missing > MAX_MISSING {
                    return Err(
                        "More than 2,000 formulas have no saved result. Recalculate and save the workbook in Excel first.",
                    );
                }
                cells.push(at.to_string());
            }
            let title = titles[i]
                .0
                .replace(char::is_control, " ")
                .replace('\'', "''");
            addresses.push(format!("'{title}': {}", cells.join(", ")));
        }
        checked.push(sheet.checked);
        sheet.table.tint = Table::tint_for(tables.len());
        tables.push(sheet.table);
        caches.push(sheet.caches);
        fills.push(sheet.filled);
        wides.push(sheet.wide);
    }
    let refs: Vec<_> = tables
        .iter()
        .enumerate()
        .flat_map(|(i, t)| {
            t.sheet
                .cells()
                .values()
                .filter(|c| c.is_formula())
                .flat_map(move |c| names::references(&c.input).into_iter().map(move |r| (i, r)))
        })
        .collect();
    for (owner, r) in refs {
        let Some(i) = r.source(&tables, owner) else {
            continue;
        };
        let max = r.reference.rect().max;
        let t = &mut tables[i];
        if r.reference.start.col.is_some() && max.col < layout::MAX_TABLE_COLS {
            t.cols = t.cols.max(max.col + 1);
        }
        if r.reference.start.row.is_some() && max.row < layout::MAX_TABLE_ROWS {
            t.rows = t.rows.max(max.row + 1);
        }
    }
    // Titles go as far as their merged cells, unless that would leave no room for the data.
    let wides = tables.iter().zip(wides).map(|(t, wide)| t.cols.max(wide));
    let wides: Vec<_> = wides.collect();
    if wides.iter().sum::<u32>() <= crate::engine::refs::MAX_COLS {
        for (t, wide) in tables.iter_mut().zip(wides) {
            t.cols = wide;
        }
    }
    if tables.iter().map(|t| t.cols).sum::<u32>() > crate::engine::refs::MAX_COLS {
        return Err("This workbook exceeds the 702-column limit across all sheets.");
    }
    for (t, filled) in tables.iter_mut().zip(&fills) {
        for c in t.cols..layout::MAX_TABLE_COLS {
            t.sheet.reset_width(c);
        }
        t.hidden_rows.retain(|r| *r < t.rows);
        t.hidden_cols.retain(|c| *c < t.cols);
        t.heights = super::rows::sound(std::mem::take(&mut t.heights), t.rows);
        t.keep_some();
        let blanks: Vec<_> = t
            .sheet
            .cells()
            .keys()
            .copied()
            .filter(|p| p.col >= t.cols || p.row >= t.rows)
            .collect();
        for at in blanks {
            if t.sheet.style(at).borders.iter().any(Option::is_some) {
                report.omit("Borders outside the table", 1);
            }
            t.sheet.put(at, Cell::default());
        }
        t.join_opened();
        trim_borders(t, filled, &mut report);
    }
    Ok(Workbook {
        tables,
        titles,
        caches,
        checked,
        fills,
        report,
        missing,
        addresses: addresses.join("\n"),
    })
}

pub(super) fn open(book: Workbook, name: &str, calculate: bool) -> Read<(Project, Report)> {
    if book.missing > 0 && !calculate {
        return Err(REFRESH);
    }
    let Workbook {
        tables,
        titles,
        mut caches,
        checked,
        mut fills,
        mut report,
        ..
    } = book;
    let mut p = Project::new(name.into(), tables);
    for round in 0..8 {
        super::opening::check()?;
        let mut all = vec![];
        for (i, cached) in caches.iter().enumerate() {
            for &at in &checked[i] {
                if !matches!(p.results.value(i, at), Value::Num(n) if n.is_finite())
                    || !p.results.area(i, at).is_single()
                {
                    return Err(
                        "A formula or its input didn’t produce a single number. Recalculate and save the workbook in Excel first.",
                    );
                }
            }
            for (&at, value) in cached {
                super::opening::check()?;
                let safe = names::references(p.tables[i].sheet.input(at))
                    .iter()
                    .all(|r| r.target(&p.tables, i).is_some())
                    && p.results
                        .inspect(&p.tables, i, at, p.tables[i].sheet.input(at), |e, _| {
                            supported(e, &[])
                        });
                let same = |at: Pos, saved: &Value| match (p.results.value(i, at), saved) {
                    (Value::Num(a), Value::Num(b)) => {
                        (a - b).abs() <= 1e-10 * a.abs().max(b.abs()).max(f64::MIN_POSITIVE)
                    }
                    (a, b) => a == *b,
                };
                // It has to fill the same cells with the same values, too.
                let single = (Rect::cell(at), vec![]);
                let (area, saved) = fills[i].get(&at).unwrap_or(&single);
                let same = match value {
                    Some(v) => same(at, v),
                    None => calculate && checked[i].contains(&at),
                } && p.results.area(i, at) == *area
                    && (saved.len() + 1 == area.iter().count())
                    && saved.iter().all(|(at, v)| same(*at, v));
                if !safe || !same {
                    if checked[i].contains(&at) {
                        return Err(REFRESH);
                    }
                    let why = if safe {
                        "different result"
                    } else {
                        "unsupported formula"
                    };
                    all.push((i, at, why));
                }
            }
        }
        if all.is_empty() {
            break;
        }
        // What a wrong formula fills is as wrong, here and in the file.
        let mut unsure = vec![BTreeSet::new(); p.tables.len()];
        for &(i, at, _) in &all {
            unsure[i].insert(at);
            let saved = fills[i].get(&at).map(|(area, _)| *area);
            let areas = saved.into_iter().chain([p.results.area(i, at)]);
            unsure[i].extend(areas.flat_map(|area| area.iter()));
        }
        let first: Vec<_> = all
            .iter()
            .copied()
            .filter(|&(i, at, _)| {
                round == 7
                    || !names::references(p.tables[i].sheet.input(at))
                        .iter()
                        .filter_map(|r| r.target(&p.tables, i))
                        .any(|(j, r)| {
                            (r.min.col..=r.max.col).any(|c| {
                                unsure[j]
                                    .range(Pos::new(c, r.min.row)..=Pos::new(c, r.max.row))
                                    .next()
                                    .is_some()
                            })
                        })
            })
            .collect();
        let fix = if first.is_empty() { all } else { first };
        for (i, at, why) in fix {
            let value = caches[i].remove(&at).flatten().ok_or(REFRESH)?;
            let (_, saved) = fills[i].remove(&at).unwrap_or((Rect::cell(at), vec![]));
            for (at, value) in std::iter::once((at, value)).chain(saved) {
                let area = p.tables[i].area(at);
                if at != area.min {
                    // It would hide this.
                    p.tables[i].unmerge(&[area]);
                }
                let sheet = &mut p.tables[i].sheet;
                let mut cell = sheet.cell(at).cloned().unwrap_or_default();
                cell.input = input(&value).into();
                sheet.put(at, cell);
            }
            report.value(&titles[i].0, at, why);
        }
        super::opening::check()?;
        p.recalculate();
    }
    // A fitted height belongs to the whole worksheet row. Once the sheet splits,
    // only one of the tables may still contain the text that made the row tall.
    for t in &mut p.tables {
        t.heights.retain(|r, h| t.fitted.get(r) != Some(&*h));
    }
    super::opening::check()?;
    Ok((super::xlsx_regions::split(p)?, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Format, Rect, pattern::Pattern};

    fn changed(path: &str, change: impl FnOnce(String) -> String) -> Vec<u8> {
        let mut p = zipped::read(include_bytes!("../../tests/fixtures/open-1900.xlsx")).unwrap();
        let old = String::from_utf8(p.remove(path).unwrap()).unwrap();
        p.insert(path.into(), change(old).into_bytes());
        super::super::xlsx::zip(
            p.into_iter()
                .map(|(p, v)| (p, String::from_utf8(v).unwrap()))
                .collect(),
        )
        .unwrap()
    }

    #[test]
    fn durations_import_financial_excel_formulas_as_cached_values() {
        let bytes = changed("xl/worksheets/data.xml", |_| {
            r#"<worksheet><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Settlement</t></is></c><c r="B1" t="inlineStr"><is><t>Maturity</t></is></c><c r="C1" t="inlineStr"><is><t>Duration</t></is></c></row><row r="2"><c r="C2"><f>IF(A2="",0,DURATION(A2,B2,5%,5%,1))</f><v>0</v></c></row></sheetData></worksheet>"#.into()
        });
        let (mut p, skipped) = read(&bytes, "Bonds").unwrap();
        assert!(skipped.saved > 0);
        let at = Pos::new(2, 1);
        assert_eq!(p.tables[0].sheet.input(at), "0");
        p.tables[0].sheet.enter(Pos::new(0, 1), "1/5/2026");
        p.tables[0].sheet.enter(Pos::new(1, 1), "1/5/2027");
        p.recalculate();
        assert_eq!(p.results.value(0, at), Value::Num(0.0));
    }

    #[test]
    fn excel_workbooks_keep_every_sheet_and_live_shared_formulas() {
        let (mut p, n) = read(
            include_bytes!("../../tests/fixtures/open-1900.xlsx"),
            "Orders",
        )
        .unwrap();
        assert_eq!(n.saved, 1);
        let detail = n.details();
        assert!(detail.contains("'Data & costs'!A3: unsupported formula"));
        assert!(!detail.contains("B3") && !detail.contains("MYSTERY"));
        assert_eq!(
            p.tables.iter().map(|t| &*t.name).collect::<Vec<_>>(),
            ["Data & costs", "Summary"]
        );
        assert_eq!(p.results.value(0, Pos::new(2, 1)), Value::num(46027.0));
        assert_eq!(p.results.value(1, Pos::new(1, 0)), Value::text("007"));
        assert!(p.tables[0].hidden_rows.contains(&1) && p.tables[0].hidden_cols.contains(&3));
        assert_eq!(p.tables[0].sheet.input(Pos::new(1, 3)), "=SUM(B3,4)");
        assert!(p.tables[1].sheet.input(Pos::new(1, 0)).contains("XLOOKUP("));
        p.tables[0].sheet.enter(Pos::new(1, 1), "200%");
        p.recalculate();
        assert_eq!(p.results.value(0, Pos::new(1, 3)), Value::num(10.0));
        assert_eq!(p.results.value(1, Pos::new(0, 0)), Value::num(12.0));
        let p = read(include_bytes!("../../tests/fixtures/open-1904.xlsx"), "Old")
            .unwrap()
            .0;
        assert_eq!(p.results.value(0, Pos::new(2, 1)), Value::num(1462.0));
    }

    #[test]
    fn fa4_excel_general_keeps_shared_formulas_out_of_percent_format() {
        let (mut p, _) = read(
            include_bytes!("../../tests/fixtures/open-1900.xlsx"),
            "Orders",
        )
        .unwrap();
        let at = Pos::new(1, 2);
        assert_eq!(p.results.display(0, at), "4.125");
        assert_eq!(p.results.display(0, Pos::new(1, 3)), "8.125");
        assert_eq!(p.results.display(0, Pos::new(1, 1)), "12.50%");
        assert_eq!(
            p.tables[0].sheet.style(at).format,
            Format::Custom(Pattern::new("General"))
        );
        p.tables[0].sheet.enter(Pos::new(1, 1), "200%");
        p.recalculate();
        assert_eq!(p.results.display(0, at), "6");
    }

    #[test]
    fn fa4_general_blanks_do_not_join_independent_excel_regions() {
        for (style, count) in [("", 3), (" s=\"1\"", 2)] {
            let bytes = changed("xl/worksheets/data.xml", |_| {
                format!(
                    "<worksheet><sheetData><row r=\"1\">\
                 <c r=\"A1\" t=\"inlineStr\"><is><t>First</t></is></c>\
                 <c r=\"B1\" t=\"inlineStr\"><is><t>Amount</t></is></c>\
                 <c r=\"C1\"{style}/>\
                 <c r=\"D1\" t=\"inlineStr\"><is><t>Second</t></is></c>\
                 <c r=\"E1\" t=\"inlineStr\"><is><t>Amount</t></is></c>\
                 </row><row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>Ali</t></is></c>\
                 <c r=\"B2\"><v>2</v></c><c r=\"D2\" t=\"inlineStr\"><is><t>Bo</t></is></c>\
                 <c r=\"E2\"><v>3</v></c></row></sheetData></worksheet>"
                )
            });
            let mut parts = zipped::read(&bytes).unwrap();
            parts.insert("xl/worksheets/summary.xml".into(), b"<worksheet/>".to_vec());
            let bytes = super::super::xlsx::zip(
                parts
                    .into_iter()
                    .map(|(p, v)| (p, String::from_utf8(v).unwrap()))
                    .collect(),
            )
            .unwrap();
            let (p, _) = read(&bytes, "Regions").unwrap();
            assert_eq!(p.tables.len(), count, "{style}");
            assert_eq!(
                p.tables[0].sheet.style(Pos::new(1, 1)).format,
                Format::Custom(Pattern::new("General"))
            );
            if style.is_empty() {
                assert_eq!(p.tables[0].cols, 2);
                assert_eq!(p.results.value(1, Pos::new(1, 1)), Value::num(3.0));
            } else {
                assert_eq!(p.tables[0].cols, 5);
            }
        }
    }

    #[test]
    fn fa4_general_source_quantities_do_not_override_other_units() {
        let (mut p, _) = read(
            include_bytes!("../../tests/fixtures/open-1900.xlsx"),
            "Orders",
        )
        .unwrap();
        let t = &mut p.tables[0];
        t.sheet.enter(Pos::new(0, 2), "2");
        t.sheet.enter(Pos::new(0, 3), "1:30");
        t.sheet.restyle(Rect::cell(Pos::new(0, 3)), |s| {
            s.format = Format::Custom(Pattern::new("[h]:mm"))
        });
        for (col, formula) in [
            (1, "=A3*A4"),
            (2, "=A3*A4"),
            (3, "=A4*A3"),
            (4, "=A3+DATE(2026,1,5)"),
            (5, "=DATE(2026,1,5)+A3"),
        ] {
            t.sheet.enter(Pos::new(col, 3), formula);
        }
        p.recalculate();
        let got: Vec<_> = (1..=5)
            .map(|col| p.results.display(0, Pos::new(col, 3)))
            .collect();
        assert_eq!(got, ["0.125", "3:00", "3:00", "Jan 7, 2026", "Jan 7, 2026"]);
    }

    #[test]
    fn fa4_typing_literal_units_into_general_keeps_rates_and_percentages() {
        let (mut p, _) = read(
            include_bytes!("../../tests/fixtures/open-1900.xlsx"),
            "Orders",
        )
        .unwrap();
        p.tables[0].sheet.enter(Pos::new(0, 2), "$50");
        p.tables[0].sheet.enter(Pos::new(0, 0), "25%");
        p.tables[0]
            .sheet
            .enter(Pos::new(2, 3), "=TIME(1,30,0)*24*A3");
        p.recalculate();
        assert_eq!(p.results.display(0, Pos::new(0, 2)), "$50.00");
        assert_eq!(p.results.display(0, Pos::new(0, 0)), "25%");
        assert_eq!(p.results.display(0, Pos::new(2, 3)), "$75.00");
        assert_eq!(p.results.display(0, Pos::new(1, 2)), "4.125");
    }

    #[test]
    fn fa4b_excel_without_styles_keeps_general_formula_results() {
        let mut shown = vec![];
        for (formula, cache) in [
            ("50%", "0.5"),
            ("TIME(12,0,0)", "0.5"),
            ("DATE(2026,1,5)", "46027"),
            ("PMT(0,10,1000)", "-100"),
        ] {
            let mut parts =
                zipped::read(include_bytes!("../../tests/fixtures/open-1900.xlsx")).unwrap();
            parts.insert("xl/worksheets/data.xml".into(), format!(
                "<worksheet><sheetData><row r=\"1\"><c r=\"A1\"><f>{formula}</f><v>{cache}</v></c></row></sheetData></worksheet>"
            ).into_bytes());
            parts.insert("xl/worksheets/summary.xml".into(), b"<worksheet/>".to_vec());
            let path = "xl/_rels/workbook.xml.rels";
            let links = String::from_utf8(parts.remove(path).unwrap()).unwrap().replace(
                r#"<Relationship Id="styles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#, "");
            parts.insert(path.into(), links.into_bytes());
            let bytes = super::super::xlsx::zip(
                parts
                    .into_iter()
                    .map(|(p, v)| (p, String::from_utf8(v).unwrap()))
                    .collect(),
            )
            .unwrap();
            let (p, _) = read(&bytes, "General").unwrap();
            assert_eq!(
                p.tables[0].sheet.input(Pos::new(0, 0)),
                format!("={formula}")
            );
            shown.push(p.results.display(0, Pos::new(0, 0)));
        }
        assert_eq!(shown, ["0.5", "0.5", "46027", "-100"]);
    }

    #[test]
    fn fa3_excel_import_keeps_matching_wildcard_search_live() {
        let bytes = changed("xl/worksheets/data.xml", |s| {
            s.replace("SUM(B2,4)", "SEARCH(\"?\",\"cat?\")")
                .replace("<v>4.125</v>", "<v>1</v>")
        });
        let (mut p, _) = read(&bytes, "Orders").unwrap();
        let at = Pos::new(1, 2);
        assert_eq!(p.tables[0].sheet.input(at), "=SEARCH(\"?\",\"cat?\")");
        assert_eq!(p.results.value(0, at), Value::num(1.0));
        p.tables[0].sheet.enter(at, "=SEARCH(\"~?\",\"cat?\")");
        p.recalculate();
        assert_eq!(p.results.value(0, at), Value::num(4.0));
    }

    #[test]
    fn excel_workbooks_keep_cached_differences_and_refuse_missing_results() {
        let bytes = changed("xl/worksheets/data.xml", |s| {
            s.replace("SUM(B2,4)", "FIND(\"?\",\"cat?\")")
                .replace("<v>4.125</v>", "<v>1</v>")
        });
        let (p, n) = read(&bytes, "Orders").unwrap();
        assert!(n.saved >= 2);
        assert!(n.details().contains("'Data & costs'!B3: different result"));
        assert_eq!(p.tables[0].sheet.input(Pos::new(1, 2)), "1");
        let bytes = changed("xl/worksheets/data.xml", |s| s.replace("<v>99</v>", ""));
        assert_eq!(read(&bytes, "Orders").err(), Some(REFRESH));
        for bytes in [
            changed("xl/worksheets/data.xml", |s| {
                s.replace("r=\"F2\"", "r=\"CW2\"")
            }),
            changed("xl/worksheets/data.xml", |s| {
                s.replace("r=\"F2\"", "r=\"A2\"")
            }),
            changed("xl/_rels/workbook.xml.rels", |s| {
                s.replace("worksheets/summary.xml", "worksheets/data.xml")
            }),
        ] {
            assert!(read(&bytes, "Orders").is_err());
        }
    }

    #[test]
    fn excel_lists_only_add_choices_to_plain_cells_inside_the_grid() {
        let bytes = changed("xl/worksheets/summary.xml", |_| {
            r#"<worksheet><sheetData>
                <row r="1"><c r="A1" t="str"><v>Open</v></c><c r="B1" t="str"><v>007</v></c></row>
                <row r="2"><c r="B2" t="str"><f>IF(TRUE,"Open","Done")</f><v>Open</v></c></row>
                <row r="3"><c r="A3" t="str"><v>Done</v></c><c r="B3"><v>4</v></c></row>
            </sheetData><dataValidations count="6">
                <dataValidation type="list" sqref="A1:A3"><formula1>"Open,In progress,Done"</formula1></dataValidation>
                <dataValidation type="list" sqref="B1"><formula1>"007,008"</formula1></dataValidation>
                <dataValidation type="list" sqref="B2"><formula1>"Open,Done"</formula1></dataValidation>
                <dataValidation type="list" sqref="B3"><formula1>Prices</formula1></dataValidation>
                <dataValidation type="list" sqref="A1:A1048576"><formula1>"A,B"</formula1></dataValidation>
                <dataValidation type="list" sqref="B3" showErrorMessage="1"><formula1>"A,B"</formula1></dataValidation>
            </dataValidations></worksheet>"#.into()
        });
        let (p, report) = read(&bytes, "Orders").unwrap();
        let t = &p.tables[1];
        assert_eq!((t.cols, t.rows), (2, 3));
        for row in 0..3 {
            let menu = Format::Menu(Pattern::new("Open\nIn progress\nDone"));
            assert_eq!(t.sheet.style(Pos::new(0, row)).format, menu);
            assert!(t.sheet.style(Pos::new(1, row)).format.is_general());
        }
        assert_eq!(p.results.value(1, Pos::new(0, 1)), Value::Empty);
        assert_eq!(p.results.value(1, Pos::new(1, 0)), Value::text("007"));
        assert!(t.sheet.input(Pos::new(1, 1)).starts_with("=IF("));
        assert!(report.details().contains("Excel lists not included: 5"));
    }

    #[test]
    fn excel_lists_keep_separate_ranges_and_reject_partial_rules() {
        let bytes = changed("xl/worksheets/summary.xml", |_| {
            r#"<worksheet><sheetData>
                <row r="1"><c r="A1" t="str"><v>Open</v></c><c r="B1" t="str"><v>Keep</v></c></row>
                <row r="2"><c r="B2"><f>1+1</f><v>2</v></c></row>
                <row r="3"><c r="A3" t="str"><v>Gap</v></c></row>
                <row r="4"><c r="A4" t="str"><v>Done</v></c></row>
            </sheetData><dataValidations count="3">
                <dataValidation type="list" sqref="A1:A2  A4"><formula1>"Open,Done"</formula1></dataValidation>
                <dataValidation type="list" sqref="B1 B2"><formula1>"Yes,No"</formula1></dataValidation>
                <dataValidation type="list" sqref="B3 A1:A1048576"><formula1>"Yes,No"</formula1></dataValidation>
            </dataValidations></worksheet>"#.into()
        });
        let (p, report) = read(&bytes, "Tasks").unwrap();
        assert!(report.details().contains("Excel lists not included: 2."));
        let (copy, _) = xlsx::workbook(&p).unwrap();
        let (again, _) = read(&copy, "Tasks").unwrap();
        for project in [&p, &again] {
            let sheet = &project.tables[1].sheet;
            for row in [0, 1, 3] {
                let menu = Format::Menu(Pattern::new("Open\nDone"));
                assert_eq!(sheet.style(Pos::new(0, row)).format, menu);
            }
            assert_eq!(sheet.input(Pos::new(0, 1)), "");
            assert_eq!(sheet.input(Pos::new(0, 2)), "Gap");
            assert_eq!(sheet.input(Pos::new(1, 1)), "=1+1");
            for at in [Pos::new(0, 2), Pos::new(1, 0), Pos::new(1, 2)] {
                assert!(!matches!(sheet.style(at).format, Format::Menu(_)));
            }
        }
    }

    #[test]
    fn excel_reports_original_addresses_even_after_splitting_a_sheet() {
        let bytes = changed("xl/worksheets/summary.xml", |_| {
            r#"<worksheet><sheetData>
                <row r="1"><c r="A1"><v>1</v></c></row>
                <row r="4"><c r="E4"><f>1+1</f><v>3</v></c></row>
            </sheetData></worksheet>"#
                .into()
        });
        let (p, report) = read(&bytes, "Orders").unwrap();
        assert_eq!(p.tables.len(), 3);
        assert_eq!(p.tables[2].sheet.input(Pos::new(0, 0)), "3");
        assert_eq!(report.saved, 2);
        let detail = report.details();
        assert!(detail.contains("'Summary'!E4: different result"));
        assert!(!detail.contains("Summary (2)") && !detail.contains("1+1"));
    }

    #[test]
    fn excel_workbooks_refuse_uncalculated_totals_but_keep_empty_text() {
        for cache in ["", "<v/>"] {
            let bytes = changed("xl/worksheets/data.xml", |s| {
                s.replace("<v>4.125</v>", cache)
            });
            assert_eq!(read(&bytes, "Orders").err(), Some(REFRESH));
        }
        let bytes = changed("xl/worksheets/data.xml", |s| {
            s.replace(
                "<c r=\"A3\"><f>_xlfn.MYSTERY(2)</f><v>99</v></c>",
                "<c r=\"A3\" t=\"str\"><f>IF(TRUE,\"\",1)</f><v/></c>",
            )
        });
        let (p, _) = read(&bytes, "Orders").unwrap();
        assert_eq!(p.results.value(0, Pos::new(0, 2)), Value::text(""));
        assert!(p.tables[0].sheet.input(Pos::new(0, 2)).starts_with("=IF("));
    }

    #[test]
    fn excel_workbooks_named_ranges_use_values_while_let_stays_live() {
        let bytes = changed("xl/worksheets/data.xml", |s| {
            s.replace(
                "_xlfn.MYSTERY(2)",
                "IFERROR(VLOOKUP(A2,PriceList,2,FALSE),0)",
            )
            .replace("<v>99</v>", "<v>0</v>")
            .replace("SUM(B2,4)", "LET(items,B2:B2,SUM(items)+4)")
        });
        let (p, n) = read(&bytes, "Orders").unwrap();
        assert!(n.saved >= 1);
        assert_eq!(p.tables[0].sheet.input(Pos::new(0, 2)), "0");
        assert!(p.tables[0].sheet.input(Pos::new(1, 2)).starts_with("=LET("));
    }

    #[test]
    fn excel_workbooks_oversized_ranges_use_saved_values_even_when_zero() {
        let bytes = changed("xl/worksheets/data.xml", |s| {
            s.replace("_xlfn.MYSTERY(2)", "COUNT(B5:B5000)")
                .replace("<v>99</v>", "<v>0</v>")
        });
        let (p, n) = read(&bytes, "Orders").unwrap();
        assert_eq!(n.saved, 1);
        assert_eq!(p.tables[0].sheet.input(Pos::new(0, 2)), "0");
    }

    #[test]
    fn excel_workbooks_referenced_blank_cells_keep_hidden_rows_widths_and_styles() {
        let bytes = changed("xl/worksheets/data.xml", |s| {
            s.replace("</cols>", "<col min=\"8\" max=\"8\" width=\"30\"/><col min=\"9\" max=\"9\" width=\"77\"/></cols>")
                .replace(
                    "<row r=\"1\">",
                    "<row r=\"1\"><c r=\"G1\"><f>SUM(B5:H100)</f><v>0</v></c>",
                )
                .replace(
                    "</sheetData>",
                    r#"<row r="100" hidden="1" ht="53" customHeight="1"><c r="H100" s="1"/></row>
                       <row r="101" ht="47" customHeight="1"/></sheetData>"#,
                )
        });
        let (p, _) = read(&bytes, "Orders").unwrap();
        let t = &p.tables[0];
        assert_eq!((t.cols, t.rows), (8, 100));
        assert!(t.hidden_rows.contains(&99));
        assert_eq!(t.heights, [(99, 53.0)].into());
        assert_eq!(t.sheet.width(7), 225.0);
        assert_eq!(t.sheet.width(8), crate::engine::sheet::DEFAULT_COL_WIDTH);
        assert_eq!(
            t.sheet.style(Pos::new(7, 99)).format.kind(),
            crate::engine::Format::Percent
        );
    }

    #[test]
    fn excel_layout_follows_the_original_rows_and_columns_when_a_sheet_splits() {
        let bytes = changed("xl/worksheets/summary.xml", |_| {
            r#"<worksheet>
                <sheetViews>
                    <sheetView workbookViewId="1"/>
                    <sheetView workbookViewId="0" showGridLines="false">
                        <pane xSplit="1.0" ySplit="1" state="frozenSplit"/>
                    </sheetView>
                </sheetViews>
                <sheetFormatPr defaultRowHeight="15"/>
                <sheetData>
                    <row r="1" ht="15" customHeight="1"><c r="A1"><v>1</v></c><c r="C1"><v>2</v></c></row>
                    <row r="2" ht="72" customHeight="0"><c r="A2"><v>3</v></c></row>
                    <row r="4" ht="42.5" customHeight="true"><c r="A4"><v>4</v></c><c r="E4"><v>5</v></c></row>
                    <row r="40" ht="100" customHeight="1"/>
                </sheetData>
            </worksheet>"#.into()
        });
        let (p, _) = read(&bytes, "Parts").unwrap();
        assert_eq!(p.tables.len(), 5);
        let panes = |t: &Table| (t.freeze_col, t.freeze_row, t.gridlines);
        assert_eq!(panes(&p.tables[0]), (false, false, true));
        assert_eq!(panes(&p.tables[1]), (true, true, false));
        assert_eq!(panes(&p.tables[2]), (false, true, false));
        assert_eq!(panes(&p.tables[3]), (true, false, false));
        assert_eq!(panes(&p.tables[4]), (false, false, false));
        assert!(p.tables[1].heights.is_empty());
        assert_eq!(p.tables[4].heights, [(0, 42.5)].into());
    }

    #[test]
    fn excel_layout_does_not_treat_a_split_or_several_rows_as_one_frozen_row() {
        for pane in [
            r#"<pane state="split" xSplit="1" ySplit="1"/>"#,
            r#"<pane state="frozen" xSplit="1.5" ySplit="2"/>"#,
        ] {
            let bytes = changed("xl/worksheets/data.xml", |s| {
                s.replace(
                    "<cols>",
                    &format!("<sheetViews><sheetView workbookViewId=\"0\">{pane}</sheetView></sheetViews><cols>"),
                )
            });
            let (p, _) = read(&bytes, "Orders").unwrap();
            let t = &p.tables[0];
            assert!(t.gridlines && !t.freeze_row && !t.freeze_col);
        }
    }

    #[test]
    fn excel_workbooks_round_trip_values_widths_and_literal_strings() {
        let mut t = Table::new("Costs", Sheet::default());
        t.sheet.header = false;
        (t.cols, t.rows) = (2, 2);
        t.sheet.enter(Pos::new(0, 0), "'007");
        t.sheet.enter(Pos::new(1, 0), "12%");
        t.sheet.enter(Pos::new(1, 1), "=SUM(B1,2)");
        t.sheet.set_width(0, 150.0);
        t.sheet.restyle(Rect::cell(Pos::new(1, 0)), |s| {
            s.format = crate::engine::Format::Percent
        });
        let p = Project::new("Costs".into(), vec![t]);
        let bytes = super::super::xlsx::workbook(&p).unwrap().0;
        let (q, n) = read(&bytes, "Costs").unwrap();
        assert_eq!(n.saved, 0);
        assert!(n.details().is_empty());
        assert_eq!(q.results.value(0, Pos::new(0, 0)), Value::text("007"));
        assert_eq!(q.results.value(0, Pos::new(1, 1)), Value::num(2.12));
        assert_eq!(q.tables[0].sheet.width(0), 150.0);
        assert!(q.tables[0].sheet.input(Pos::new(1, 1)).starts_with('='));
    }
}
