use super::*;
use crate::canvas::{controls, formats, menus};
use crate::engine::{HAlign, Tint, VAlign, value::literal_text};

const CONTROLS: &str = "Checkbox, Star Rating, Pop-Up Menu, Stepper and Slider cannot be set with format_cells. For cells that already use them, change only their look.";

const CURRENCIES: [&str; 10] = [
    "USD", "EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "CNY", "INR", "MXN",
];

pub(super) fn tool() -> Json {
    let colors: Vec<_> = Tint::ALL
        .into_iter()
        .chain([Tint::Black, Tint::White])
        .chain(Tint::shades())
        .map(|t| Some(t.name()))
        .chain([None])
        .collect();
    let mut fields = json!({
        "table": {"type": "string", "description": "Table id or name from list_canvases."},
        "range": {"type": ["string", "array"], "items": {"type": "string"}, "description": "A range such as B2:D5 or B:B, or several ranges as one undo step. Hidden cells are left alone."},
        "format": {"oneOf": [{"enum": ["Auto", "Automatic", "Number", "Currency", "Percent", "Date", "Time", "Duration", "Text", "Plain Text", "Numeral System"]}, {"type": "object", "properties": {"Custom": {"type": "string", "description": "A pattern as in Excel: 0.0, #,##0, \"about \"0, yyyy-mm-dd. Words in it also show in formula cells that take over the format."}}, "required": ["Custom"], "additionalProperties": false}], "description": "A number or text Style format from read_table, or a friendly format name. Checkbox, Star Rating and Pop-Up Menu cannot be set; existing controls keep their format."},
        "base": {"type": "integer", "minimum": 2, "maximum": 36, "description": "Base for Numeral System. Default: 2."},
        "places": {"type": "integer", "minimum": 0, "maximum": 64, "description": "Minimum places for Numeral System. Default: 0."},
        "negative": {"enum": ["Minus Sign", "Two’s Complement"], "description": "Negative numbers in Numeral System. Two’s Complement requires base 2, 8 or 16."},
        "currency": {"enum": CURRENCIES, "description": "Code when format is Currency. Default: USD."},
        "decimals": {"type": ["integer", "null"], "minimum": 0, "maximum": 10, "description": "Null uses the format’s decimals."},
        "size": {"type": ["integer", "null"], "minimum": 6, "maximum": 96, "description": "Text size in points; null uses the usual size."},
        "color": {"enum": colors, "description": "Palette name; null clears the text color."},
        "fill": {"enum": colors, "description": "Palette name; null clears the fill."},
        "align": {"enum": ["Left", "Center", "Right", null]},
        "valign": {"enum": ["Top", "Middle", "Bottom", null]},
        "clear": {"type": "boolean", "description": "Reset the look before applying other fields. Existing checkbox, rating and menu formats stay as they are. Default: false."},
    });
    for key in ["bold", "italic", "underline", "strike", "wrap"] {
        fields[key] = json!({"type": "boolean"});
    }
    mcp::tool(
        "format_cells",
        "Format numbers and text with the sparse Style fields from read_table. Omitted fields stay as they are. Existing controls can change their look, not their format. No change is an error.",
        false,
        &["table", "range"],
        fields,
    )
}

#[derive(Deserialize)]
pub(super) struct Cells {
    table: String,
    range: Json,
    #[serde(flatten)]
    look: Look,
}

#[derive(Deserialize, Default)]
struct Look {
    #[serde(default, deserialize_with = "given")]
    control: Option<Json>,
    #[serde(default, deserialize_with = "given")]
    format: Option<Json>,
    currency: Option<String>,
    #[serde(default, deserialize_with = "given")]
    base: Option<u8>,
    #[serde(default, deserialize_with = "given")]
    places: Option<u8>,
    #[serde(default, deserialize_with = "given")]
    negative: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    wrap: Option<bool>,
    #[serde(default, deserialize_with = "given")]
    decimals: Option<Option<u8>>,
    #[serde(default, deserialize_with = "given")]
    size: Option<Option<u8>>,
    #[serde(default, deserialize_with = "given")]
    color: Option<Option<Tint>>,
    #[serde(default, deserialize_with = "given")]
    fill: Option<Option<Tint>>,
    #[serde(default, deserialize_with = "given")]
    align: Option<Option<HAlign>>,
    #[serde(default, deserialize_with = "given")]
    valign: Option<Option<VAlign>>,
    #[serde(default)]
    clear: bool,
}

fn given<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

fn format(value: Json, currency: Option<&str>) -> Result<Format, String> {
    let names = "Automatic|Auto|Number|Currency|Percent|Date|Time|Duration|Plain Text|Text|Checkbox|Rating|Star Rating|Pop-Up Menu|Menu|Stepper|Slider";
    let named = |name: &str| names.split('|').find(|n| n.eq_ignore_ascii_case(name));
    let value = value
        .as_str()
        .and_then(named)
        .map_or(value.clone(), Json::from);
    if matches!(
        value.as_str(),
        Some("Checkbox" | "Rating" | "Star Rating" | "Pop-Up Menu" | "Menu" | "Stepper" | "Slider")
    ) || value.get("Menu").is_some()
    {
        return Err(CONTROLS.into());
    }
    let Some(name) = value.as_str() else {
        if !value
            .as_object()
            .is_some_and(|v| v.len() == 1 && v.iter().all(|(k, v)| k == "Custom" && v.is_string()))
        {
            return Err("Choose a listed number or text format, or {\"Custom\": \"0.00\"}.".into());
        }
        return from(value);
    };
    let id =
        match name {
            "Currency" => {
                let code = currency.unwrap_or("USD");
                let n = CURRENCIES
                    .iter()
                    .position(|c| *c == code)
                    .ok_or("Choose a listed currency code.")?;
                let menus::Row::Do(_, id, _) = formats::MONEY[n] else {
                    unreachable!()
                };
                if id == "usd" { "currency" } else { id }.to_owned()
            }
            "Automatic" => "auto".into(),
            "Plain Text" => "text".into(),
            "Time" => "pattern:h:mm am/pm".into(),
            "Duration" => "pattern:[h]:mm".into(),
            "Auto" | "Number" | "Percent" | "Date" | "Text" => return from(value),
            _ => return Err(
                "Choose Automatic, Number, Currency, Percent, Date, Time, Duration or Plain Text."
                    .into(),
            ),
        };
    let mut st = Style::default();
    crate::actions::style_change(&id, st, String::new).expect("format command")(&mut st);
    Ok(st.format)
}

/// What stays when a look is taken away: what there is to click.
pub(in crate::canvas) fn cleared(st: Style) -> Style {
    let clicked = controls::known(st.format) || st.control.is_some();
    Style {
        format: if clicked { st.format } else { Format::Auto },
        control: st.control,
        ..Style::default()
    }
}

impl Look {
    fn prepare(self) -> Result<impl Fn(&mut Style), String> {
        let numeral = self.format.as_ref().and_then(Json::as_str) == Some("Numeral System");
        if !numeral && (self.base.is_some() || self.places.is_some() || self.negative.is_some()) {
            return Err("Use Numeral System with a base, places or negative number style.".into());
        }
        if numeral && self.decimals.is_some() {
            return Err("Use places instead of decimals with Numeral System.".into());
        }
        let negative = match self.negative.as_deref() {
            None | Some("Minus Sign") => false,
            Some("Two’s Complement") => true,
            _ => return Err("Choose Minus Sign or Two’s Complement.".into()),
        };
        if self.control.is_some() {
            return Err(CONTROLS.into());
        }
        if self.currency.is_some()
            && self.format.as_ref().and_then(Json::as_str) != Some("Currency")
        {
            return Err("Use format Currency with a currency code.".into());
        }
        let format = self
            .format
            .map(|f| {
                if numeral {
                    crate::engine::numeral::Numeral::new(
                        self.base.unwrap_or(2),
                        self.places.unwrap_or(0),
                        negative,
                    )
                    .map(|n| n.format())
                    .map_err(str::to_owned)
                } else {
                    format(f, self.currency.as_deref())
                }
            })
            .transpose()?;
        if format.is_some_and(|f| crate::engine::numeral::Numeral::of(f).is_some())
            && self.decimals.is_some_and(|d| d.is_some())
        {
            return Err("Use places instead of decimals with Numeral System.".into());
        }
        Ok(move |st: &mut Style| {
            if self.clear {
                *st = cleared(*st);
            }
            if let Some(f) = format {
                st.format = f;
                if crate::engine::numeral::Numeral::of(f).is_some() {
                    st.decimals = None;
                }
            }
            st.bold = self.bold.unwrap_or(st.bold);
            st.italic = self.italic.unwrap_or(st.italic);
            st.underline = self.underline.unwrap_or(st.underline);
            st.strike = self.strike.unwrap_or(st.strike);
            st.wrap = self.wrap.unwrap_or(st.wrap);
            st.decimals = self.decimals.unwrap_or(st.decimals);
            st.size = self.size.unwrap_or(st.size);
            st.color = self.color.unwrap_or(st.color);
            st.fill = self.fill.unwrap_or(st.fill);
            st.align = self.align.unwrap_or(st.align);
            st.valign = self.valign.unwrap_or(st.valign);
        })
    }
}

pub(super) fn cells(s: &mut Canvas, a: Cells, who: &str, tx: &mut Tx) -> Reply {
    let (p, i) = open(s, &a.table, tx)?;
    let names = a.range.as_array().cloned().unwrap_or_else(|| vec![a.range]);
    if names.is_empty() {
        return Err("Give at least one range, such as A1:D5.".into());
    }
    let ranges = names
        .iter()
        .map(|r| {
            exact(
                &s.projects[p].tables[i],
                r.as_str().ok_or("Write ranges as text, such as A1:D5.")?,
            )
        })
        .collect::<Result<Vec<_>, String>>()?;
    // The look of a merged cell is that of its first one, also when a range begins within it.
    let merges = &s.projects[p].tables[i].merges;
    let firsts = |r: &Rect| {
        let (r, areas) = (*r, merges.touching(*r));
        let firsts = areas
            .map(|area| area.min)
            .filter(move |at| !r.contains(*at));
        firsts.map(Rect::cell).collect::<Vec<_>>()
    };
    let firsts: Vec<_> = ranges.iter().flat_map(firsts).collect();
    let asked = ranges.len();
    let ranges = [ranges, firsts].concat();
    let changing_format = a.look.format.is_some();
    let change = a.look.prepare()?;
    let t = &s.projects[p].tables[i];
    for at in ranges
        .iter()
        .flat_map(Rect::iter)
        .filter(|at| t.visible(*at))
    {
        let Some(cell) = t.sheet.cell(at) else {
            continue;
        };
        if changing_format && (controls::known(cell.style.format) || cell.style.control.is_some()) {
            return Err(CONTROLS.into());
        }
        let mut after = cell.style;
        change(&mut after);
        let effective = if changing_format {
            after.format
        } else {
            s.projects[p].results.format(i, at)
        };
        if crate::engine::numeral::Numeral::of(effective).is_some()
            && after.decimals.is_some()
            && after.decimals != cell.style.decimals
        {
            return Err("Use places instead of decimals with Numeral System.".into());
        }
        if after.format == Format::Text
            && cell.style.format != Format::Text
            && (cell.is_formula()
                || &*cell.input == "'"
                || matches!(
                    s.projects[p].results.value(i, at),
                    Value::Num(_) | Value::Bool(_)
                ))
        {
            return Err(
                "Text would change stored values. Keep their format or choose other cells.".into(),
            );
        }
    }
    let t = &s.projects[p].tables[i];
    if !ranges.iter().flat_map(Rect::iter).any(|at| {
        let mut after = t.sheet.style(at);
        change(&mut after);
        t.visible(at) && after != t.sheet.style(at)
    }) {
        return Err(
            "Nothing changed. Choose format, bold, color, fill or another Style field.".into(),
        );
    }
    let project = &s.projects[p];
    if project
        .tables
        .iter()
        .any(|t| t.filter.is_some() || t.pivot.is_some())
    {
        let mut preview = Project::bare(project.id, project.name.clone(), project.tables.clone());
        preview.active = project.active;
        preview.far = project.far;
        preview.keep_heading(project.by_heading());
        preview.selected = project.selected.clone();
        preview.charts = project.charts.clone();
        preview.chart = project.chart;
        for r in &ranges {
            restyle(&mut preview, i, *r, &change);
        }
        preview
            .results
            .at(project.results.moment(), &preview.tables);
        preview.refresh();
        let hidden = if project.selected.is_empty() {
            let i = project.active.0;
            lost_visible(&project.tables[i], &preview.tables[i], project.range())
        } else {
            project.selected.iter().any(|&i| {
                lost_visible(
                    &project.tables[i],
                    &preview.tables[i],
                    all(&project.tables[i]),
                )
            })
        };
        let manual = project
            .tables
            .iter()
            .zip(&preview.tables)
            .any(|(a, b)| a.hidden_rows != b.hidden_rows || a.hidden_cols != b.hidden_cols);
        if hidden || manual || (preview.active, preview.far) != (project.active, project.far) {
            return Err("That formatting would hide or move the selection. Clear the filter or choose other cells first.".into());
        }
    }
    let before = s.project().active;
    s.record();
    let project = &mut s.projects[p];
    for r in &ranges {
        restyle(project, i, *r, &change);
    }

    fn lost_visible(before: &Table, after: &Table, r: Rect) -> bool {
        before
            .visible_rows()
            .filter(|row| (r.min.row..=r.max.row).contains(row))
            .any(|row| row >= after.rows || !after.row_visible(row))
            || before
                .visible_cols()
                .filter(|col| (r.min.col..=r.max.col).contains(col))
                .any(|col| col >= after.cols || !after.col_visible(col))
    }
    project
        .results
        .at(project.results.moment(), &project.tables);
    project.refresh();
    let name = project.tables[i].name.clone();
    done(
        s,
        format!("{who} formatted {} in “{name}”.", count(asked, "range")),
        before,
        tx,
    );
    let mut reply = report(s, p, i, None, &[]);
    // A look at the result saves reading the table again.
    let project = &s.projects[p];
    let cells = ranges.iter().flat_map(|r| r.iter());
    let shown = cells.filter(|at| {
        project.tables[i]
            .sheet
            .cell(*at)
            .is_some_and(|c| !c.input.is_empty())
    });
    let shown = shown
        .take(12)
        .map(|at| (at.to_string(), json!(project.results.display(i, at))));
    reply["now_shows"] = Json::Object(shown.collect());
    Ok(reply)
}

fn restyle(p: &mut Project, i: usize, range: Rect, change: &impl Fn(&mut Style)) {
    let t = &mut p.tables[i];
    for at in range.iter().filter(|at| t.visible(*at)).collect::<Vec<_>>() {
        let Some(mut cell) = t.sheet.cell(at).cloned() else {
            continue;
        };
        let mut after = cell.style;
        change(&mut after);
        if cell.style.format == Format::Text
            && after.format != Format::Text
            && !cell.input.is_empty()
        {
            cell.input = literal_text(&cell.input).into();
        } else if cell.style.format != Format::Text
            && after.format == Format::Text
            && let Some(text) = cell.input.strip_prefix('\'')
        {
            cell.input = text.into();
        }
        t.sheet.put(at, cell);
    }
    t.restyle_cells(range, |style, _| change(style));
}
