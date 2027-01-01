//! Independent worksheet regions become tables without changing their references.

use super::{Project, Table, merges::inside, names};
use crate::engine::{Format, Pos, Rect, Sheet, Style, parse::Tok, refs::MAX_COLS};
use std::collections::{BTreeMap, BTreeSet};

fn full(t: &Table) -> Rect {
    Rect::new(Pos::new(0, 0), Pos::new(t.cols - 1, t.rows - 1))
}
fn runs(values: BTreeSet<u32>) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = vec![];
    for n in values {
        if let Some(last) = out.last_mut().filter(|(_, hi)| *hi + 1 == n) {
            last.1 = n;
        } else {
            out.push((n, n));
        }
    }
    out
}
fn regions(p: &Project, i: usize) -> Vec<Rect> {
    let t = &p.tables[i];
    let cells: Vec<_> = t
        .sheet
        .cells()
        .iter()
        .filter(|(_, c)| {
            let mut style = c.style;
            // General is Excel’s default, not a visible style for an empty cell.
            if style.format.is_general() {
                style.format = Format::Auto;
            }
            if style.size == Some(11) {
                style.size = None;
            }
            style.valign = None;
            style.align = None;
            style.color = None;
            !c.input.is_empty() || c.note.is_some() || style != Style::default()
        })
        .flat_map(|(&at, c)| {
            // All of a merged cell belongs together, whether its other cells have something or
            // not, and so does all that a formula fills.
            let cell = match t.is_covered(at) {
                true => Rect::cell(at),
                false => t.area(at),
            };
            let filled = c.is_formula().then(|| p.results.area(i, at).iter());
            cell.iter().chain(filled.into_iter().flatten())
        })
        .collect();
    if cells.is_empty() {
        return vec![full(t)];
    }
    let cols = runs(cells.iter().map(|p| p.col).collect());
    let rows = runs(cells.iter().map(|p| p.row).collect());
    let mut found = BTreeMap::new();
    for p in cells {
        let at = (
            cols.partition_point(|(_, hi)| *hi < p.col),
            rows.partition_point(|(_, hi)| *hi < p.row),
        );
        let r = found.entry(at).or_insert(Rect::cell(p));
        *r = Rect::new(
            Pos::new(r.min.col.min(p.col), r.min.row.min(p.row)),
            Pos::new(r.max.col.max(p.col), r.max.row.max(p.row)),
        );
    }
    let mut out: Vec<_> = found.into_values().collect();
    out.sort_by_key(|r| (r.min.row, r.min.col));
    out
}
fn contextual(input: &str) -> bool {
    let masked = names::masked(input);
    let (tokens, _) = crate::engine::parse::tokenize(&masked);
    tokens.array_windows().any(|[a,b]| matches!((&a.tok,&b.tok),
        (Tok::Name(n),Tok::Open) if matches!(&**n,"ROW"|"COLUMN"|"ADDRESS"|"INDIRECT"|"OFFSET"|"FORMULATEXT"|
            "SUMIF"|"SUMIFS"|"AVERAGEIF"|"AVERAGEIFS"|"COUNTIF"|"COUNTIFS"|"COUNTBLANK"|"MAXIFS"|"MINIFS"|"LOOKUP")))
}
struct Region {
    source: usize,
    range: Rect,
    name: String,
}
pub(super) fn split(p: Project) -> Result<Project, &'static str> {
    if p.tables
        .iter()
        .flat_map(|t| t.sheet.cells().values())
        .any(|c| c.is_formula() && contextual(&c.input))
    {
        return Ok(p);
    }
    let mut areas: Vec<_> = (0..p.tables.len()).map(|i| regions(&p, i)).collect();
    for (i, regions) in areas.iter_mut().enumerate() {
        let t = &p.tables[i];
        if regions.iter().any(|r| {
            (r.min.col..=r.max.col).all(|c| t.hidden_cols.contains(&c))
                || (r.min.row..=r.max.row).all(|r| t.hidden_rows.contains(&r))
        }) {
            *regions = vec![full(t)];
        }
    }
    for (i, t) in p.tables.iter().enumerate() {
        super::opening::check()?;
        for c in t.sheet.cells().values().filter(|c| c.is_formula()) {
            for r in names::references(&c.input) {
                if let Some((j, r)) = r.target(&p.tables, i) {
                    if !areas[j]
                        .iter()
                        .any(|a| a.contains(r.min) && a.contains(r.max))
                    {
                        areas[j] = vec![full(&p.tables[j])];
                    }
                }
            }
        }
    }
    if areas.iter().flatten().map(|r| r.cols()).sum::<u32>() > MAX_COLS
        || areas
            .iter()
            .zip(&p.tables)
            .all(|(a, t)| a.len() == 1 && a[0] == full(t))
    {
        return Ok(p);
    }
    let mut taken: Vec<_> = p.tables.iter().map(|t| t.name.clone()).collect();
    let mut all = vec![];
    for (i, areas) in areas.into_iter().enumerate() {
        for (n, range) in areas.into_iter().enumerate() {
            let name = if n == 0 {
                p.tables[i].name.clone()
            } else {
                let name = (2..)
                    .map(|n| format!("{} ({n})", p.tables[i].name))
                    .find(|name| !taken.iter().any(|old| names::same(old, name)))
                    .unwrap();
                taken.push(name.clone());
                name
            };
            all.push(Region {
                source: i,
                range,
                name,
            });
        }
    }
    let targets: Vec<Vec<_>> = (0..p.tables.len())
        .map(|i| all.iter().filter(|a| a.source == i).collect())
        .collect();
    let mut tables = vec![];
    for a in &all {
        super::opening::check()?;
        let source = &p.tables[a.source];
        let mut t = Table::new(&a.name, Sheet::default());
        t.sheet.header = false;
        t.gridlines = source.gridlines;
        t.freeze_row = source.freeze_row && a.range.min.row == 0;
        t.freeze_col = source.freeze_col && a.range.min.col == 0;
        (t.cols, t.rows) = (a.range.cols(), a.range.rows());
        t.tint = Table::tint_for(tables.len());
        let cells = (a.range.min.col..=a.range.max.col).flat_map(|col| {
            source
                .sheet
                .cells()
                .range(Pos::new(col, a.range.min.row)..=Pos::new(col, a.range.max.row))
        });
        for (&at, c) in cells {
            let mut c = c.clone();
            if c.is_formula() {
                let mut input = c.input.to_string();
                for r in names::references(&c.input).into_iter().rev() {
                    let Some((j, range)) = r.target(&p.tables, a.source) else {
                        continue;
                    };
                    let Some(target) = targets[j]
                        .iter()
                        .copied()
                        .find(|a| a.range.contains(range.min) && a.range.contains(range.max))
                    else {
                        continue;
                    };
                    let mut moved = r.reference;
                    for corner in std::iter::once(&mut moved.start).chain(moved.end.iter_mut()) {
                        if let Some(c) = &mut corner.col {
                            c.at -= target.range.min.col;
                        }
                        if let Some(r) = &mut corner.row {
                            r.at -= target.range.min.row;
                        }
                    }
                    input.replace_range(
                        r.span,
                        &format!("{}{moved}", names::qualifier(&target.name)),
                    );
                }
                c.input = input.into();
            }
            t.sheet.put(
                Pos::new(at.col - a.range.min.col, at.row - a.range.min.row),
                c,
            );
        }
        for col in a.range.min.col..=a.range.max.col {
            t.sheet
                .set_width(col - a.range.min.col, source.sheet.width(col));
            if source.hidden_cols.contains(&col) {
                t.hidden_cols.insert(col - a.range.min.col);
            }
        }
        for row in a.range.min.row..=a.range.max.row {
            if source.hidden_rows.contains(&row) {
                t.hidden_rows.insert(row - a.range.min.row);
            }
            if let Some(&h) = source.heights.get(&row) {
                t.heights.insert(row - a.range.min.row, h);
            }
        }
        let there = |p: Pos| Pos::new(p.col - a.range.min.col, p.row - a.range.min.row);
        let areas = source.merges.touching(a.range);
        let areas = areas.filter(|area| inside(a.range, *area));
        t.merges = areas
            .map(|area| Rect::new(there(area.min), there(area.max)))
            .collect();
        t.keep_some();
        tables.push(t);
    }
    super::opening::check()?;
    let q = Project::with_id(p.id, p.name.clone(), tables);
    for (i, a) in all.iter().enumerate() {
        for &at in q.tables[i].sheet.cells().keys() {
            let old = Pos::new(at.col + a.range.min.col, at.row + a.range.min.row);
            if p.results.value(a.source, old) != q.results.value(i, at) {
                return Ok(p);
            }
        }
    }
    Ok(q)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Style, Tint, Value};

    fn book(summary: &str, formula: &str) -> Project {
        let mut t = Table::new("North", Sheet::default());
        t.sheet.header = false;
        (t.cols, t.rows) = (5, 6);
        for (at, s) in [
            (Pos::new(0, 0), "Item"),
            (Pos::new(1, 0), "Cost"),
            (Pos::new(0, 1), "Tea"),
            (Pos::new(1, 1), "3"),
            (Pos::new(1, 2), "=SUM(B2:B2)"),
            (Pos::new(3, 4), "5"),
            (Pos::new(4, 4), "Rate"),
            (Pos::new(4, 5), formula),
        ] {
            t.sheet.enter(at, s);
        }
        t.sheet.set_width(3, 180.0);
        t.hidden_rows.insert(5);
        t.hidden_cols.insert(3);
        t.sheet.restyle(Rect::cell(Pos::new(4, 5)), |s| {
            *s = Style {
                bold: true,
                fill: Some(Tint::White),
                ..Default::default()
            }
        });
        let mut s = Table::new("Summary", Sheet::default());
        (s.cols, s.rows) = (1, 1);
        s.sheet.header = false;
        s.sheet.enter(Pos::new(0, 0), summary);
        Project::new("Regions".into(), vec![t, s])
    }
    fn opened(p: &Project) -> Project {
        let bytes = super::super::xlsx::workbook(p).unwrap().0;
        super::super::xlsx_read::read(&bytes, "Regions").unwrap().0
    }

    #[test]
    fn excel_regions_split_independent_tables_and_rebase_absolute_references() {
        let p = opened(&book("=North::E6+North::B3", "=$D$5*2"));
        assert_eq!(
            p.tables.iter().map(|t| &*t.name).collect::<Vec<_>>(),
            ["North", "North (2)", "Summary"]
        );
        let t = &p.tables[1];
        assert_eq!((t.cols, t.rows), (2, 2));
        assert_eq!(t.sheet.input(Pos::new(1, 1)), "='North (2)'::$A$1*2");
        assert_eq!(t.sheet.width(0), 180.0);
        assert!(t.hidden_cols.contains(&0) && t.hidden_rows.contains(&1));
        assert!(t.sheet.style(Pos::new(1, 1)).bold);
        assert_eq!(p.results.value(2, Pos::new(0, 0)), Value::num(13.0));
        let mut p = p;
        p.tables[1].sheet.enter(Pos::new(0, 0), "7");
        p.recalculate();
        assert_eq!(p.results.value(2, Pos::new(0, 0)), Value::num(17.0));
    }

    #[test]
    fn excel_regions_fit_wrapped_rows_independently_after_a_split() {
        let mut t = Table::new("Orders", Sheet::default());
        t.sheet.header = false;
        (t.cols, t.rows) = (3, 1);
        let first = Pos::new(0, 0);
        t.sheet.enter(first, "Coffee\nbeans");
        t.sheet.enter(Pos::new(2, 0), "Tea");
        let mut p = opened(&Project::new("Orders".into(), vec![t]));
        assert_eq!(p.tables.len(), 2);
        let tall = p.tables[0].height(0);
        assert!(p.tables[1].height(0) < tall);
        p.tables[1].sheet.enter(first, "One\nTwo\nThree");
        p.recalculate();
        assert!(p.tables[1].height(0) > tall);
        assert_eq!(p.tables[0].height(0), tall);
    }

    #[test]
    fn excel_regions_keep_bridging_and_position_sensitive_formulas_live() {
        for p in [
            book("=SUM(North::A1:E6)", "=$D$5*2"),
            book("=North::E6", "=ROW()"),
        ] {
            let p = opened(&p);
            assert_eq!(p.tables.len(), 2);
            assert_eq!((p.tables[0].cols, p.tables[0].rows), (5, 6));
            assert!(p.tables[0].sheet.input(Pos::new(4, 5)).starts_with('='));
        }
    }

    #[test]
    fn excel_regions_keep_implicit_payment_ranges_together() {
        let mut orders = Table::new("Orders", Sheet::default());
        (orders.cols, orders.rows) = (2, 4);
        for (r, s) in ["Status", "Paid", "Unpaid", "Paid"].iter().enumerate() {
            orders.sheet.enter(Pos::new(0, r as u32), s);
        }
        orders
            .sheet
            .enter(Pos::new(1, 0), "=SUMIF(A2:A4,\"Paid\",Payments::A2)");
        let mut payments = Table::new("Payments", Sheet::default());
        (payments.cols, payments.rows) = (1, 4);
        for (r, s) in [(0, "Amount"), (1, "10"), (3, "30")] {
            payments.sheet.enter(Pos::new(0, r), s);
        }
        let p = opened(&Project::new("Orders".into(), vec![orders, payments]));
        assert_eq!(p.results.value(0, Pos::new(1, 0)), Value::num(40.0));
        assert_eq!(p.tables.len(), 2);
    }

    fn signups(formula: &str) -> Project {
        let mut signups = Table::new("Signups", Sheet::default());
        (signups.cols, signups.rows) = (1, 6);
        signups.sheet.enter(Pos::new(0, 0), "Name");
        signups.sheet.enter(Pos::new(0, 1), "Ada");
        let mut totals = Table::new("Summary", Sheet::default());
        (totals.cols, totals.rows) = (1, 10);
        totals.sheet.enter(Pos::new(0, 0), "Slots");
        totals.sheet.enter(Pos::new(0, 1), "Event");
        totals.sheet.enter(Pos::new(0, 2), "Time");
        totals.sheet.enter(Pos::new(0, 9), formula);
        let source = Project::new("Signups".into(), vec![signups, totals]);
        let bytes = super::super::xlsx::workbook(&source).unwrap().0;
        let mut parts = super::super::zipped::read(&bytes).unwrap();
        let path = "xl/worksheets/sheet1.xml";
        let mut sheet = String::from_utf8(parts.remove(path).unwrap()).unwrap();
        for row in 3..=6 {
            if let Some(start) = sheet.find(&format!("<c r=\"A{row}\"")) {
                let end = start + sheet[start..].find("</c>").unwrap() + 4;
                sheet.replace_range(start..end, "");
            }
        }
        parts.insert(path.into(), sheet.into_bytes());
        let bytes = super::super::xlsx::zip(
            parts
                .into_iter()
                .map(|(p, v)| (p, String::from_utf8(v).unwrap()))
                .collect(),
        )
        .unwrap();
        super::super::xlsx_read::read(&bytes, "Signups").unwrap().0
    }

    #[test]
    fn excel_regions_preserve_verified_blank_counts_after_recalculation() {
        let p = signups("=COUNTIF(Signups::A2:A6,\"\")");
        let i = p.tables.len() - 1;
        let (&at, _) = p.tables[i]
            .sheet
            .cells()
            .iter()
            .find(|(_, c)| c.input.contains("COUNTIF"))
            .unwrap();
        assert_eq!(p.results.value(i, at), Value::num(4.0));
    }

    #[test]
    fn excel_regions_keep_masked_availability_counts_correct_after_new_entries() {
        let mut p = signups("=IF(COUNTIF(Signups::A2:A6,\"\")>0,\"Open\",\"Full\")");
        p.tables[0].sheet.enter(Pos::new(0, 2), "Ben");
        p.recalculate();
        let i = p.tables.len() - 1;
        let (&at, _) = p.tables[i]
            .sheet
            .cells()
            .iter()
            .find(|(_, c)| c.input.contains("COUNTIF"))
            .unwrap();
        assert_eq!(p.results.value(i, at), Value::text("Open"));
    }

    #[test]
    fn excel_regions_keep_entirely_hidden_helpers_hidden() {
        let mut t = Table::new("Orders", Sheet::default());
        (t.cols, t.rows) = (4, 2);
        for (at, s) in [
            (Pos::new(0, 0), "Order"),
            (Pos::new(1, 0), "Cost"),
            (Pos::new(0, 1), "1"),
            (Pos::new(1, 1), "10"),
            (Pos::new(3, 0), "Helper"),
            (Pos::new(3, 1), "30"),
        ] {
            t.sheet.enter(at, s);
        }
        t.hidden_cols.insert(3);
        let p = opened(&Project::new("Orders".into(), vec![t]));
        assert_eq!(p.tables.len(), 1);
        assert!(p.tables[0].hidden_cols.contains(&3));
    }

    #[test]
    fn excel_regions_keep_blank_color_keys_beside_status_labels() {
        let mut t = Table::new("Status", Sheet::default());
        (t.cols, t.rows) = (2, 3);
        for (r, (tint, label)) in [
            (Tint::Red, "Late"),
            (Tint::Yellow, "Waiting"),
            (Tint::Green, "Done"),
        ]
        .iter()
        .enumerate()
        {
            t.sheet.enter(Pos::new(1, r as u32), label);
            t.sheet
                .restyle(Rect::cell(Pos::new(0, r as u32)), |s| s.fill = Some(*tint));
        }
        let p = opened(&Project::new("Status".into(), vec![t]));
        assert_eq!(p.tables[0].cols, 2);
        assert!((0..3).all(|r| p.tables[0].sheet.style(Pos::new(0, r)).fill.is_some()));
    }

    #[test]
    fn excel_regions_avoid_name_collisions_and_preserve_the_column_limit() {
        let mut p = book("=North::E6", "=$D$5*2");
        let mut t = Table::new("North (2)", Sheet::default());
        (t.cols, t.rows) = (1, 1);
        t.sheet.enter(Pos::new(0, 0), "1");
        p.tables.push(t);
        p.recalculate();
        let p = opened(&p);
        assert_eq!(p.tables[1].name, "North (3)");
        let mut t = Table::new("Many", Sheet::default());
        (t.cols, t.rows) = (3, 900);
        for r in (0..900).step_by(3) {
            for c in 0..3 {
                t.sheet.enter(Pos::new(c, r), "1");
            }
        }
        let p = opened(&Project::new("Many".into(), vec![t]));
        assert_eq!(p.tables.len(), 1);
        assert_eq!(p.tables[0].cols, 3);
    }
}
