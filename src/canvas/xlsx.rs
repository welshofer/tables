#[cfg(test)]
pub(super) use super::xlsx_formulas::formula;
use super::xlsx_formulas::{Formula, formula_at};
use super::{Project, Table, borders, controls, names, table_styles::summary, view, zipped};
use crate::engine::borders::{Border, Line};
use crate::engine::value::ErrorKind;
use crate::engine::{Format, HAlign, Pos, Rect, Style, VAlign, Value, pattern::Pattern};
use crate::theme::theme;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;
use std::hash::Hash;

const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
const LARGE: &str = "This canvas is too large for Excel.";
type Written<T> = Result<T, &'static str>;
type Paint = (Style, Option<u32>, u32, String);
macro_rules! append {
    ($out:ident => $part:literal) => {
        let _ = write!($out, $part);
    };
}
mod columns;
mod notes;

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('\r', "&#13;")
        .replace('\n', "&#10;")
        .replace('\t', "&#9;")
}
pub(super) fn forbidden(c: char) -> bool {
    (c < ' ' && !matches!(c, '\t' | '\n' | '\r')) || matches!(c, '\u{fffe}' | '\u{ffff}')
}
fn text(s: &str) -> Result<String, &'static str> {
    if s.encode_utf16().count() > 32_767 {
        return Err("Some text is too long for Excel. Shorten it to 32,767 characters.");
    }
    let mut out = String::new();
    for (i, c) in s.char_indices() {
        let escape = s.as_bytes().get(i..i + 7).is_some_and(|b| {
            b.starts_with(b"_x") && b[6] == b'_' && b[2..6].iter().all(u8::is_ascii_hexdigit)
        });
        if escape {
            out += "_x005F_";
        } else if forbidden(c) {
            _ = write!(out, "_x{:04X}_", c as u32);
        } else {
            out.push(c);
        }
    }
    Ok(xml(&out))
}
fn short(s: &str, limit: usize) -> String {
    let mut out: String = s.chars().take(limit).collect();
    while out.encode_utf16().count() > limit {
        out.pop();
    }
    out.trim_end_matches([' ', '\'']).into()
}
pub(super) fn sheet_names(tables: &[Table]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for table in tables {
        let clean = table.name.replace(
            |c: char| "[]:*?/\\".contains(c) || c.is_control() || forbidden(c),
            "-",
        );
        let base = clean.trim_matches(|c: char| c.is_whitespace() || c == '\'');
        let base = if base.is_empty() { "Table" } else { base };
        let mut name = short(base, 31);
        let mut number = 2;
        while names::same(&name, "History") || out.iter().any(|old| names::same(old, &name)) {
            let suffix = format!(" {number}");
            name = short(base, 31 - suffix.len()) + &suffix;
            number += 1;
        }
        out.push(name);
    }
    out
}

/// Keep the totals, but only a few original workbook addresses, never the cells' contents.
#[derive(Default)]
pub(super) struct Report {
    pub(super) saved: usize,
    pub(super) sheets_missing_drawings: usize,
    reasons: BTreeMap<&'static str, usize>,
    examples: Vec<String>,
    omitted: BTreeMap<&'static str, usize>,
    lists: BTreeMap<&'static str, Pattern>,
}

pub(super) fn plain_choice(word: &str) -> bool {
    !word.is_empty()
        && word.trim() == word
        && word.chars().all(|c| c.is_alphabetic() || c == ' ')
        && matches!(crate::engine::value::parse_literal(word).0, Value::Text(_))
}

pub(super) const MAX_LIST_RANGES: usize = 4096;

impl Report {
    /// Both directions use the same subset. Patterns live until quit, so bound the
    /// number of distinct lists in a workbook before interning any new one.
    pub(super) fn menu(&mut self, list: &str) -> Option<Pattern> {
        if let Some(&known) = self.lists.get(list) {
            return Some(known);
        }
        // Excel counts the delimiting quotes and commas in the 255 UTF-16 units.
        if self.lists.len() >= 256 || list.encode_utf16().take(254).count() > 253 {
            return None;
        }
        let mut seen = BTreeSet::new();
        for word in list.split('\n') {
            if !plain_choice(word) || !seen.insert(word) || seen.len() > controls::MAX_CHOICES {
                return None;
            }
        }
        let menu = Pattern::new(list);
        self.lists.insert(menu.text(), menu);
        Some(menu)
    }

    pub(super) fn value(&mut self, sheet: &str, at: Pos, reason: &'static str) {
        self.saved += 1;
        *self.reasons.entry(reason).or_default() += 1;
        if self.examples.len() < 5 {
            let sheet = sheet.replace(char::is_control, " ").replace('\'', "''");
            self.examples.push(format!("'{sheet}'!{at}: {reason}"));
        }
    }

    pub(super) fn omit(&mut self, what: &'static str, n: usize) {
        if n > 0 {
            *self.omitted.entry(what).or_default() += n;
        }
    }

    pub(super) fn details(self) -> String {
        let mut lines = Vec::new();
        if self.sheets_missing_drawings > 0 {
            let sheets = super::count(self.sheets_missing_drawings, "worksheet");
            lines.push(format!(
                "Drawings were skipped on {sheets}. Keep the original workbook for charts, images and shapes."
            ));
        }
        if self.saved > 0 {
            let reasons: Vec<_> = self
                .reasons
                .iter()
                .map(|(why, n)| format!("{why}: {n}"))
                .collect();
            lines.push(format!(
                "Formulas as values: {} ({}).",
                self.saved,
                reasons.join(", ")
            ));
            let more = self.saved - self.examples.len();
            lines.extend(self.examples);
            if more > 0 {
                lines.push(format!("and {more} more."));
            }
        }
        for (what, n) in self.omitted {
            lines.push(format!("{what} not included: {n}."));
        }
        lines.join("\n")
    }
}

/// What is in a cell of a workbook besides its value.
enum Holds {
    Entry,
    Formula(Formula, Rect),
    /// A part of the result of a formula in another cell.
    Result,
}
fn cell(at: Pos, value: &Value, holds: &Holds, style: usize, format: Format) -> Written<String> {
    let string = match holds {
        Holds::Entry => "inlineStr",
        _ => "str",
    };
    let (mut f, mut list) = (String::new(), "");
    if let Holds::Formula(formula, area) = holds {
        let text = xml(&formula.text);
        if formula.lists {
            // The mark leads to the metadata, which says that the result fills what it needs.
            list = " cm=\"1\"";
            append!(f => "<f t=\"array\" ref=\"{area}\">{text}</f>");
        } else {
            append!(f => "<f>{text}</f>");
        }
    }
    let (kind, value) = match value {
        Value::Empty => ("n", String::new()),
        Value::Num(n) if !n.is_finite() => ("e", "#NUM!".into()),
        Value::Num(n) => {
            // Excel alone pretends that 1900 had a leap day.
            let date = format.kind() == Format::Date
                && !matches!(format, Format::Custom(p) if crate::engine::date::hours_only(p.text()));
            let n = n - f64::from(u8::from(date && (1.0..61.0).contains(n)));
            ("n", n.to_string())
        }
        Value::Bool(b) => ("b", u8::from(*b).to_string()),
        // Excel knows no others in a file.
        Value::Err(ErrorKind::Circular | ErrorKind::Parse | ErrorKind::Spill) => {
            ("e", "#VALUE!".into())
        }
        Value::Err(e) => ("e", e.text().into()),
        v => (string, text(&v.as_text().unwrap_or_default())?),
    };
    let body = if kind == "inlineStr" {
        format!("<is><t xml:space=\"preserve\">{value}</t></is>")
    } else {
        format!("{f}<v>{value}</v>")
    };
    Ok(format!(
        "<c r=\"{at}\" s=\"{style}\" t=\"{kind}\"{list}>{body}</c>"
    ))
}
fn number_format(style: Style, value: &Value) -> String {
    if let Format::Custom(p) = style.format {
        return style
            .decimals
            .map_or(p, |d| p.with_decimals(d))
            .text()
            .into();
    }
    let shown = crate::engine::value::display(value, style.format, style.decimals);
    if matches!(style.format, Format::Number | Format::Auto)
        && style.decimals.is_none()
        && shown.contains(['E', 'e'])
        && matches!(value, Value::Num(_))
    {
        return "General".into();
    }
    let places = shown.split_once('.').map_or(0, |(_, d)| {
        d.chars().take_while(char::is_ascii_digit).count().min(12) as u8
    });
    let code = match style.format {
        Format::Text => "@",
        Format::Number => "#,##0",
        Format::Currency => "$#,##0",
        Format::Percent => "0%",
        Format::Date if matches!(value, Value::Num(n) if (n.fract() * 86_400.0).round() >= 60.0) => {
            "mmm d, yyyy h:mm am/pm"
        }
        Format::Date => "mmm d, yyyy",
        _ if style.decimals.is_some() => "0",
        _ => "General",
    };
    let places = if style.format == Format::Currency {
        2
    } else {
        places
    };
    if code == "General" {
        return code.into();
    }
    Pattern::new(code)
        .with_decimals(style.decimals.unwrap_or(places))
        .text()
        .into()
}
pub(super) fn rgb(c: rune::Color) -> u32 {
    u32::from_str_radix(&c.hex()[1..7], 16).unwrap()
}
fn share<T: Eq + Hash>(all: &mut HashMap<T, usize>, value: T) -> usize {
    let next = all.len();
    *all.entry(value).or_insert(next)
}

/// IDs are assigned on first use. Emit records at those IDs, never in hash order.
fn ordered<T: Default>(all: HashMap<T, usize>) -> Vec<T> {
    let mut records = Vec::with_capacity(all.len());
    records.resize_with(all.len(), T::default);
    for (value, id) in all {
        records[id] = value;
    }
    records
}

fn border_xml(sides: &[Option<Border>; 4]) -> String {
    let mut xml = String::from("<border>");
    for (side, tag) in [(3, "left"), (1, "right"), (0, "top"), (2, "bottom")] {
        let Some(border) = sides[side].filter(|b| b.line != Line::None) else {
            append!(xml => "<{tag}/>");
            continue;
        };
        let line = match border.line {
            Line::Thin => "thin",
            Line::Thick => "thick",
            Line::Dashed => "dashed",
            Line::None => unreachable!(),
        };
        let color = crate::theme::on_paper(border.color).1;
        append!(xml => "<{tag} style=\"{line}\"><color rgb=\"FF{color:06X}\"/></{tag}>");
    }
    xml + "<diagonal/></border>"
}

fn write_menus(out: &mut String, p: &Project, i: usize, report: &mut Report) {
    let t = &p.tables[i];
    let mut ranges: Vec<(Rect, Pattern)> = Vec::new();
    // Cells are ordered by column, then by row. Group consecutive choices without
    // filling holes or applying validation to the result of a formula.
    for (&at, cell) in t.sheet.cells() {
        let Format::Menu(list) = cell.style.format else {
            continue;
        };
        if at.col >= t.cols
            || at.row >= t.rows
            || (!cell.input.is_empty() && !plain_choice(&cell.input))
            || cell.style.decimals.is_some()
            || !t.area(at).is_single()
            || !p.results.area(i, at).is_single()
            || t.pivot.is_some()
            || report.menu(list.text()).is_none()
        {
            report.omit("Pop-up menus", 1);
            continue;
        }
        if let Some((area, last)) = ranges.last_mut()
            && *last == list
            && area.max.col == at.col
            && area.max.row + 1 == at.row
        {
            area.max = at;
        } else if ranges.len() < MAX_LIST_RANGES {
            ranges.push((Rect::cell(at), list));
        } else {
            report.omit("Pop-up menus", 1);
        }
    }
    let count = ranges.len();
    if count > 0 {
        append!(out => "<dataValidations count=\"{count}\">");
        for (area, list) in ranges {
            let choices = xml(&list.text().replace('\n', ","));
            append!(out => "<dataValidation type=\"list\" allowBlank=\"1\" showErrorMessage=\"0\" sqref=\"{area}\"><formula1>\"{choices}\"</formula1></dataValidation>");
        }
        out.push_str("</dataValidations>");
    }
}

fn styles(paints: HashMap<Paint, usize>) -> Written<String> {
    let n = paints.len();
    let mut codes = HashMap::new();
    let mut fonts = HashMap::new();
    let mut colors = HashMap::new();
    let mut xfs = String::new();
    let mut borders = HashMap::from([(border_xml(&[None; 4]), 0)]);
    let mut fills = "<fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill>".to_owned();
    for (s, bg, ink, code) in ordered(paints) {
        let id = match code.as_str() {
            "General" => 0,
            "0" => 1,
            "0.00" => 2,
            "#,##0" => 3,
            "#,##0.00" => 4,
            "0%" => 9,
            "0.00%" => 10,
            "@" => 49,
            _ => share(&mut codes, code) + 164,
        };
        let [bold, italic, strike] = [s.bold, s.italic, s.strike].map(u8::from);
        let underline = if s.underline { "single" } else { "none" };
        let size = s.points();
        let font = format!(
            "<font><b val=\"{bold}\"/><i val=\"{italic}\"/><strike val=\"{strike}\"/><u val=\"{underline}\"/><sz val=\"{size}\"/><color rgb=\"FF{ink:06X}\"/><name val=\"Arial\"/></font>"
        );
        let font = share(&mut fonts, font);
        let fill = bg.map_or(0, |bg| share(&mut colors, bg) + 2);
        let horizontal = format!("{:?}", s.align.unwrap_or(HAlign::Left)).to_lowercase();
        let vertical = match s.valign {
            Some(VAlign::Top) => "top",
            Some(VAlign::Bottom) => "bottom",
            _ => "center",
        };
        let wrap = u8::from(s.wrap);
        let border = share(&mut borders, border_xml(&s.borders));
        append!(xfs => "<xf numFmtId=\"{id}\" fontId=\"{font}\" fillId=\"{fill}\" borderId=\"{border}\" xfId=\"0\" applyFont=\"1\" applyFill=\"1\" applyBorder=\"1\" applyNumberFormat=\"1\" applyAlignment=\"1\"><alignment horizontal=\"{horizontal}\" vertical=\"{vertical}\" wrapText=\"{wrap}\"/></xf>");
    }
    let (num_count, font_count, fills_count) = (codes.len(), fonts.len(), colors.len() + 2);
    if num_count > 200 {
        return Err("Excel supports up to 200 custom number formats. Use fewer formats.");
    }
    if font_count > 512 {
        return Err("Excel supports up to 512 fonts. Use fewer text styles or colors.");
    }
    if fills_count > 256 {
        return Err("Excel supports up to 256 fills. Use fewer background colors.");
    }
    let mut nums = String::new();
    for (i, code) in ordered(codes).into_iter().enumerate() {
        let id = i + 164;
        append!(nums => "<numFmt numFmtId=\"{id}\" formatCode=\"{code}\"/>");
    }
    for bg in ordered(colors) {
        append!(fills => "<fill><patternFill patternType=\"solid\"><fgColor rgb=\"FF{bg:06X}\"/><bgColor indexed=\"64\"/></patternFill></fill>");
    }
    let fonts = ordered(fonts).concat();
    let border_count = borders.len();
    let borders = ordered(borders).concat();
    Ok(format!(
        "<styleSheet xmlns=\"{NS}\"><numFmts count=\"{num_count}\">{nums}</numFmts><fonts count=\"{font_count}\">{fonts}</fonts><fills count=\"{fills_count}\">{fills}</fills><borders count=\"{border_count}\">{borders}</borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"{n}\">{xfs}</cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>"
    ))
}
struct Writer<'a> {
    project: &'a Project,
    names: Vec<String>,
    paints: HashMap<Paint, usize>,
    report: Report,
    notes: bool,
    highlights: bool,
    omitted_borders: usize,
    /// Whether a formula works with lists.
    lists: bool,
    /// The tables' formulas with lists, whose results are formulas in Excel as well.
    filling: BTreeSet<(usize, Pos)>,
}
impl Writer<'_> {
    fn cell(
        &mut self,
        i: usize,
        at: Pos,
        slot: u32,
        highlight: Option<&impl Fn(Pos, &Value, &str, &mut Style)>,
    ) -> Written<String> {
        let p = self.project;
        let t = &p.tables[i];
        // All of a merged cell looks like its first, which alone has the content.
        let merged = t.area(at);
        let (part, at) = (at, merged.min);
        let slot = if part.row == at.row {
            slot
        } else {
            t.row_slot(at.row)
        };
        let value = if t.failed && at != Pos::new(0, 0) {
            Value::Empty
        } else {
            p.results.value(i, at)
        };
        let stored = t.sheet.cell(at);
        let input = stored.map_or("", |cell| cell.input.as_ref());
        let mut style = stored.map_or_else(Style::default, |cell| cell.style);
        if style.borders.iter().any(Option::is_some) {
            if t.in_grid(at) && merged.is_single() {
                style.borders = borders::for_excel(t, at);
            } else {
                if part == at && style.borders.iter().flatten().any(|b| b.line != Line::None) {
                    self.omitted_borders += 1;
                }
                style.borders = [None; 4];
            }
        }
        if let Some(highlight) = highlight {
            highlight(at, &value, &p.results.display(i, at), &mut style);
        }
        if matches!(style.format, Format::Auto | Format::Menu(_)) {
            style.format = p.results.format(i, at);
        }
        let theme = theme(false, false);
        let fill = style.fill.map(|f| theme.fill(f)).or_else(|| {
            if (t.sheet.header && at.row == 0) || (t.header_col && at.col == 0) {
                Some(theme.fill(t.tint))
            } else if t.is_footer(at.row) {
                Some(theme.bg.mix(theme.fill(t.tint), 0.6))
            } else if let Some(level) = t.subtotal(at.row) {
                Some(summary(&theme, theme.fill(t.tint), level + 1))
            } else if t.banded && slot % 2 == 0 {
                Some(theme.bg.mix(theme.fill(t.tint), 0.42))
            } else {
                None
            }
        });
        // Unstored cells can still carry a table fill, a rule or a spilled result.
        let area = p.results.area(i, at);
        if stored.is_none()
            && value == Value::Empty
            && merged.is_single()
            && area.is_single()
            && fill.is_none()
            && style == Style::default()
        {
            return Ok(String::new());
        }
        style.align = Some(view::alignment(style.align, &value));
        style.wrap |= input.contains('\n');
        let ink = match (&value, style.color) {
            (Value::Err(_), _) => theme.danger,
            (_, Some(f)) => theme.ink(f),
            _ => theme.text_on(style.fill),
        };
        let code = text(&number_format(style, &value))?;
        let index = share(&mut self.paints, (style, fill.map(rgb), rgb(ink), code));
        if self.paints.len() > 60_000 {
            return Err(LARGE);
        }
        if part != at {
            return cell(part, &Value::Empty, &Holds::Entry, index, style.format);
        }
        let is_formula = !t.failed && t.pivot.is_none() && stored.is_some_and(|c| c.is_formula());
        let f = is_formula
            .then(|| formula_at(input, p, i, at, &self.names))
            .flatten()
            .filter(|_| !matches!(value, Value::Err(ErrorKind::Name | ErrorKind::Circular)));
        if is_formula && f.is_none() {
            self.report
                .value(&self.names[i], at, "not compatible with Excel");
        }
        self.notes |= stored.is_some_and(|c| c.note.is_some());
        let holds = match f {
            Some(f) => {
                if f.lists {
                    self.lists = true;
                    self.filling.insert((i, at));
                }
                Holds::Formula(f, area)
            }
            None if at != area.min && self.filling.contains(&(i, area.min)) => Holds::Result,
            None => Holds::Entry,
        };
        cell(at, &value, &holds, index, style.format)
    }
    fn sheet(&mut self, i: usize, drawing: bool, notes: bool) -> Written<String> {
        let p = self.project;
        let t = &p.tables[i];
        let highlight = (!t.rules.is_empty()).then(|| t.highlighter(&p.results, i));
        self.highlights |= highlight.is_some();
        let last = Pos::new(t.cols - 1, t.rows - 1);
        let grid = u8::from(t.gridlines);
        let mut out = String::new();
        append!(out => "<worksheet xmlns=\"{NS}\"><dimension ref=\"A1:{last}\"/><sheetViews><sheetView workbookViewId=\"0\" showGridLines=\"{grid}\">");
        if t.freeze_col || t.freeze_row {
            let (x, y) = (u8::from(t.freeze_col), u8::from(t.freeze_row));
            let top = Pos::new(x.into(), y.into());
            let pane = match (x, y) {
                (1, 1) => "bottomRight",
                (1, _) => "topRight",
                _ => "bottomLeft",
            };
            append!(out => "<pane xSplit=\"{x}\" ySplit=\"{y}\" topLeftCell=\"{top}\" activePane=\"{pane}\" state=\"frozen\"/>");
        }
        let h = view::CELL_H;
        append!(out => "</sheetView></sheetViews><sheetFormatPr defaultRowHeight=\"{h}\"/><cols>");
        for c in 0..t.cols {
            let width = t.sheet.width(c) * 4.0 / 30.0;
            let col = c + 1;
            let hidden = u8::from(t.hidden_cols.contains(&c));
            append!(out => "<col min=\"{col}\" max=\"{col}\" width=\"{width}\" customWidth=\"1\" hidden=\"{hidden}\"/>");
        }
        out += "</cols><sheetData>";
        // Rows of collapsed groups are there like the others.
        let mut slot = 0;
        for r in 0..t.rows {
            let row = r + 1;
            let height = t.heights.get(&r).or(t.fitted.get(&r)).copied().unwrap_or(h);
            if height > 409.0 {
                return Err(
                    "Excel supports row heights up to 409 points. Make these rows shorter.",
                );
            }
            let hidden = u8::from(!t.row_shown(r));
            append!(out => "<row r=\"{row}\" ht=\"{height}\" customHeight=\"1\" hidden=\"{hidden}\">");
            for c in 0..t.cols {
                out += &self.cell(i, Pos::new(c, r), slot, highlight.as_ref())?;
            }
            slot += u32::from(t.row_shown(r));
            out += "</row>";
        }
        out += "</sheetData>";
        let merged: Vec<_> = t.merges.iter().collect();
        if !merged.is_empty() {
            let count = merged.len();
            append!(out => "<mergeCells count=\"{count}\">");
            for area in merged {
                append!(out => "<mergeCell ref=\"{area}\"/>");
            }
            out += "</mergeCells>";
        }
        write_menus(&mut out, p, i, &mut self.report);
        if drawing {
            append!(out => "<drawing xmlns:r=\"{REL}\" r:id=\"rId1\"/>");
        }
        if notes {
            append!(out => "<legacyDrawing xmlns:r=\"{REL}\" r:id=\"rId3\"/>");
        }
        Ok(out + "</worksheet>")
    }
}
pub(super) fn includes_hidden(p: &Project) -> bool {
    p.tables.iter().any(|t| {
        !t.hidden_cols.is_empty()
            || !t.hidden_rows.is_empty()
            || t.filtered().contains(&true)
            || t.has_folded()
    })
}

pub(super) fn workbook(p: &Project) -> Written<(Vec<u8>, String)> {
    let (bytes, mut notice, report) = export(p, false)?;
    if report.saved > 0 {
        notice.push('\n');
        notice += &report.details();
    }
    Ok((bytes, notice))
}

fn reopen_notice(total: usize, largest: usize, sheet: Option<&str>) -> String {
    const MIB: usize = 1024 * 1024;
    let why = if largest > zipped::MAX_PART {
        let what = sheet.map_or_else(|| "A workbook part".into(), |s| format!("“{s}”"));
        format!(
            "{what} exceeds the {} MiB part limit",
            zipped::MAX_PART / MIB
        )
    } else if total > zipped::MAX_BYTES {
        format!(
            "The workbook exceeds the {} MiB file limit",
            zipped::MAX_BYTES / MIB
        )
    } else {
        return String::new();
    };
    format!(" {why}. Tables can’t reopen this copy. Keep an editable Canvas copy.")
}

// A worksheet has one relationship part, shared by the chart and any notes.
fn sheet_links(id: usize, chart: bool, notes: bool) -> (String, String) {
    let mut out = format!("<Relationships xmlns=\"{PACKAGE}/relationships\">");
    if chart {
        append!(out => "<Relationship Id=\"rId1\" Type=\"{REL}/drawing\" Target=\"../drawings/drawing{id}.xml\"/>");
    }
    if notes {
        append!(out => "<Relationship Id=\"rId2\" Type=\"{REL}/comments\" Target=\"../comments{id}.xml\"/>\
            <Relationship Id=\"rId3\" Type=\"{REL}/vmlDrawing\" Target=\"../drawings/notes{id}.vml\"/>");
    }
    (
        format!("xl/worksheets/_rels/sheet{id}.xml.rels"),
        out + "</Relationships>",
    )
}

pub(super) fn export(p: &Project, include_notes: bool) -> Written<(Vec<u8>, String, Report)> {
    if p.tables.is_empty() {
        return Err("Add a table before exporting to Excel.");
    }
    let mut writer = Writer {
        project: p,
        names: sheet_names(&p.tables),
        paints: HashMap::from([((Style::default(), None, 0x1d1d1f, "General".into()), 0)]),
        report: Report::default(),
        notes: false,
        highlights: false,
        omitted_borders: 0,
        lists: false,
        filling: BTreeSet::new(),
    };
    let (mut entries, mut sheets, mut rels, mut types) =
        (vec![], String::new(), String::new(), String::new());
    let mut drawings = Vec::new();
    let included = columns::write(p, &writer.names, &mut drawings, &mut types);
    let mut note_bytes = zipped::MAX_BYTES;
    let mut note_count = 0;
    for (i, table) in p.tables.iter().enumerate() {
        let id = i + 1;
        let name = text(&writer.names[i])?;
        let chart = included.contains_key(&i);
        let count = if include_notes {
            notes::write(table, id, &mut note_bytes, &mut drawings, &mut types)?
        } else {
            0
        };
        note_count += count;
        if chart || count > 0 {
            drawings.push(sheet_links(id, chart, count > 0));
        }
        let sheet = writer.sheet(i, chart, count > 0)?;
        entries.push((format!("xl/worksheets/sheet{id}.xml"), sheet));
        append!(sheets => "<sheet name=\"{name}\" sheetId=\"{id}\" r:id=\"rId{id}\"/>");
        append!(rels => "<Relationship Id=\"rId{id}\" Type=\"{REL}/worksheet\" Target=\"worksheets/sheet{id}.xml\"/>");
        append!(types => "<Override PartName=\"/xl/worksheets/sheet{id}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>");
    }
    entries.extend(drawings);
    let id = p.tables.len() + 1;
    append!(rels => "<Relationship Id=\"rId{id}\" Type=\"{REL}/styles\" Target=\"styles.xml\"/>");
    if writer.lists {
        let (id, main) = (
            id + 1,
            "application/vnd.openxmlformats-officedocument.spreadsheetml",
        );
        append!(rels => "<Relationship Id=\"rId{id}\" Type=\"{REL}/sheetMetadata\" Target=\"metadata.xml\"/>");
        append!(types => "<Override PartName=\"/xl/metadata.xml\" ContentType=\"{main}.sheetMetadata+xml\"/>");
        entries.push(("xl/metadata.xml".into(), format!("<metadata xmlns=\"{NS}\" xmlns:xda=\"http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray\"><metadataTypes count=\"1\"><metadataType name=\"XLDAPR\" minSupportedVersion=\"120000\" copy=\"1\" pasteAll=\"1\" pasteValues=\"1\" merge=\"1\" splitFirst=\"1\" rowColShift=\"1\" clearFormats=\"1\" clearComments=\"1\" assign=\"1\" coerce=\"1\" cellMeta=\"1\"/></metadataTypes><futureMetadata name=\"XLDAPR\" count=\"1\"><bk><extLst><ext uri=\"{{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}}\"><xda:dynamicArrayProperties fDynamic=\"1\" fCollapsed=\"0\"/></ext></extLst></bk></futureMetadata><cellMetadata count=\"1\"><bk><rc t=\"1\" v=\"0\"/></bk></cellMetadata></metadata>")));
    }
    entries.push(("xl/workbook.xml".into(), format!("<workbook xmlns=\"{NS}\" xmlns:r=\"{REL}\"><workbookPr date1904=\"0\"/><bookViews><workbookView/></bookViews><sheets>{sheets}</sheets><calcPr calcId=\"0\" fullCalcOnLoad=\"1\"/></workbook>")));
    entries.push((
        "xl/_rels/workbook.xml.rels".into(),
        format!("<Relationships xmlns=\"{PACKAGE}/relationships\">{rels}</Relationships>"),
    ));
    entries.push(("_rels/.rels".into(), format!("<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>")));
    entries.push(("[Content_Types].xml".into(), format!("<Types xmlns=\"{PACKAGE}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>{types}</Types>")));
    entries.push(("xl/styles.xml".into(), styles(writer.paints)?));
    // Sheets come first. Stored ZIP entries are uncompressed, so the package
    // length also bounds the total expanded size. Don't read it all back.
    let (index, largest) = entries
        .iter()
        .enumerate()
        .map(|(i, (_, part))| (i, part.len()))
        .max_by_key(|&(_, size)| size)
        .unwrap();
    let bytes = zip(entries)?;
    let mut notice = reopen_notice(
        bytes.len(),
        largest,
        writer.names.get(index).map(String::as_str),
    );
    if includes_hidden(p) {
        notice += " The workbook includes hidden data, even in filtered rows and collapsed groups.";
    }
    let omitted = p.charts.len() - included.len();
    if let Some(first) = included.values().next() {
        let kind = if included.values().all(|kind| kind == first) {
            first.title().to_ascii_lowercase()
        } else {
            "chart".into()
        };
        let charts = super::count(included.len(), &format!("editable {kind}"));
        append!(notice => " Included {charts}.");
        if omitted > 0 {
            let others = super::count(omitted, "other canvas object");
            append!(notice => " Left out {others}.");
        }
    } else if omitted > 0 {
        notice += match p.images().next() {
            Some(_) => " Charts, text boxes and images aren’t included.",
            None => " Charts and text boxes aren’t included.",
        };
    }
    writer.report.omit("Canvas objects", omitted);
    if note_count > 0 {
        let notes = super::count(note_count, "cell note");
        append!(notice => " Included {notes}.");
    } else if writer.notes {
        notice += " Notes aren’t included.";
    }
    if writer.highlights {
        notice += " Highlighting was exported as colors, not rules.";
    }
    if writer.report.saved > 0 {
        notice += " Some formulas were exported as values.";
    }
    if writer.report.omitted.contains_key("Pop-up menus") {
        notice += " Some pop-up menus were exported as values.";
    }
    if writer.omitted_borders > 0 {
        notice += " Borders on hidden or merged cells aren’t included.";
        writer
            .report
            .omit("Borders on hidden or merged cells", writer.omitted_borders);
    }
    Ok((bytes, notice, writer.report))
}

#[cfg(test)]
#[test]
fn excel_reopen_warning_uses_the_readers_inclusive_byte_limits() {
    let (file, part) = (zipped::MAX_BYTES, zipped::MAX_PART);
    assert!(reopen_notice(file, part, Some("Orders")).is_empty());
    assert!(reopen_notice(file + 1, part, None).contains("64 MiB file"));
    let notice = reopen_notice(file, part + 1, Some("Orders"));
    assert!(notice.contains("Orders") && notice.contains("16 MiB"));
    let both = reopen_notice(file + 1, part + 1, None);
    assert!(both.contains("workbook part") && !both.contains("Orders"));
    assert_eq!(both.matches("Keep an editable Canvas copy").count(), 1);
}

fn crc(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for b in bytes {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}
fn push(out: &mut Vec<u8>, fields: &[u32], size: usize) {
    for n in fields {
        out.extend_from_slice(&n.to_le_bytes()[..size]);
    }
}
pub(super) fn zip(entries: Vec<(String, String)>) -> Written<Vec<u8>> {
    let count = u16::try_from(entries.len()).map_err(|_| LARGE)? as u32;
    let (mut out, mut dir) = (vec![], vec![]);
    for (name, text) in entries {
        let size = u32::try_from(text.len()).map_err(|_| LARGE)?;
        let offset = u32::try_from(out.len()).map_err(|_| LARGE)?;
        let length = u16::try_from(name.len()).map_err(|_| LARGE)? as u32;
        let crc = crc(text.as_bytes());
        push(&mut out, &[0x04034b50], 4);
        push(&mut out, &[20, 0x800, 0, 0, 33], 2);
        push(&mut out, &[crc, size, size], 4);
        push(&mut out, &[length, 0], 2);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(text.as_bytes());
        push(&mut dir, &[0x02014b50], 4);
        push(&mut dir, &[20, 20, 0x800, 0, 0, 33], 2);
        push(&mut dir, &[crc, size, size], 4);
        push(&mut dir, &[length, 0, 0, 0, 0], 2);
        push(&mut dir, &[0, offset], 4);
        dir.extend_from_slice(name.as_bytes());
    }
    let offset = u32::try_from(out.len()).map_err(|_| LARGE)?;
    let size = u32::try_from(dir.len()).map_err(|_| LARGE)?;
    if out.len() as u64 + dir.len() as u64 + 22 > u32::MAX as u64 {
        return Err(LARGE);
    }
    out.extend(dir);
    push(&mut out, &[0x06054b50], 4);
    push(&mut out, &[0, 0, count, count], 2);
    push(&mut out, &[size, offset], 4);
    push(&mut out, &[0], 2);
    Ok(out)
}
