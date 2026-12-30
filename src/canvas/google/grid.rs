//! Read the used portion of a Sheets grid. Keep coordinates relative to A1
//! even when Google returns several blocks with different offsets.

use super::looks;
use super::merge::{Content, words};
use super::{DEFAULT_COL_WIDTH, Finer, MAX_TABLE_COLS, MAX_TABLE_ROWS, Tab, column_width, formula};
use crate::canvas::rules::{Rule, Test};
use crate::canvas::{INITIAL_COLS, INITIAL_ROWS};
use crate::engine::{
    Format, HAlign, Pos, Rect, Style, Tint, VAlign, Value as CellValue, pattern::Pattern,
    value::parse_literal,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;
use uuid::Uuid;

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "A tab has invalid grid data. No canvas was created.";
const INVALID_CELL: &str = "A cell has an unsupported value type. No canvas was created.";
static TOO_LARGE: LazyLock<String> = LazyLock::new(|| {
    format!(
        "A tab exceeds the limit of {MAX_TABLE_ROWS} rows or {MAX_TABLE_COLS} columns. Nothing was imported."
    )
});

fn list(v: &Value) -> Result<&[Value]> {
    match v {
        Value::Null => Ok(&[]),
        Value::Array(items) => Ok(items),
        _ => Err(INVALID),
    }
}

// Sheets can omit zero-valued properties, including the first tab's ID.
fn index(v: &Value) -> Result<u32> {
    if v.is_null() {
        return Ok(0);
    }
    u32::try_from(v.as_u64().ok_or(INVALID)?).map_err(|_| INVALID)
}

// An ExtendedValue with no field set represents a blank. It must not
// overshadow an effective value (e.g. the output of a pivot or array).
pub(super) fn has_value(value: &Value) -> bool {
    !value.is_null() && !value.as_object().is_some_and(|v| v.is_empty())
}

pub(super) fn read(sheet: &Value, names: &[(String, String)]) -> Result<Tab> {
    let props = &sheet["properties"];
    if !props["sheetType"].is_null() && props["sheetType"] != "GRID" {
        return Err("Only spreadsheets with grid tabs can be imported.");
    }
    let id = i32::try_from(index(&props["sheetId"])?).map_err(|_| INVALID)?;
    let title = props["title"].as_str().ok_or(INVALID)?;
    let (_, name) = names
        .iter()
        .find(|(from, _)| from == title)
        .ok_or(INVALID)?;
    let grid = &props["gridProperties"];
    let mut widths = BTreeMap::new();
    let (mut cells, mut notes) = (Vec::new(), Vec::new());
    let mut finer = Vec::new();
    let mut colors = HashMap::new();
    let (mut cols, mut rows) = (0, 0);

    for block in list(&sheet["data"])? {
        if !block.is_object() {
            return Err(INVALID);
        }
        let x = index(&block["startColumn"])?;
        let y = index(&block["startRow"])?;
        for (col, meta) in (x..MAX_TABLE_COLS).zip(list(&block["columnMetadata"])?) {
            if let Some(px) = meta["pixelSize"].as_u64() {
                let width = column_width(px as f32);
                if width != DEFAULT_COL_WIDTH {
                    widths.insert(col, width);
                }
            }
        }
        for (dy, line) in list(&block["rowData"])?.iter().enumerate() {
            if line.is_null() {
                continue;
            }
            if !line.is_object() {
                return Err(INVALID);
            }
            let row = y.saturating_add(dy as u32);
            for (dx, cell) in list(&line["values"])?.iter().enumerate() {
                if cell.is_null() {
                    continue;
                }
                if !cell.is_object() {
                    return Err(INVALID);
                }
                let col = x.saturating_add(dx as u32);
                if let Some(note) = cell["note"].as_str().filter(|note| !note.is_empty()) {
                    notes.push((col, row, note.to_owned()));
                    (cols, rows) = (cols.max(col + 1), rows.max(row + 1));
                }
                let populated = has_value(&cell["userEnteredValue"])
                    || has_value(&cell["effectiveValue"])
                    || cell["formattedValue"]
                        .as_str()
                        .is_some_and(|s| !s.is_empty());
                if col >= MAX_TABLE_COLS || row >= MAX_TABLE_ROWS {
                    if populated {
                        return Err(&TOO_LARGE);
                    }
                    continue;
                }
                let exact = looks::exact(&cell["userEnteredFormat"]);
                if exact != [None; 4] {
                    finer.push((col, row, exact));
                }
                let mut style = style(&cell["userEnteredFormat"], &mut colors);
                let mut input = if populated {
                    cols = cols.max(col + 1);
                    rows = rows.max(row + 1);
                    input(cell, names, &mut style)?
                } else {
                    String::new()
                };
                if let Some(control) = control(&cell["dataValidation"]["condition"]) {
                    let menu = matches!(control, Format::Menu(_));
                    let number = |text: &str| parse_literal(text).0;
                    let shown = cell["formattedValue"].as_str().unwrap_or_default();
                    match style.format {
                        // 007 is text without a format that says so.
                        Format::Text if !input.is_empty() && !words(&input) => {
                            input.insert(0, '\'');
                        }
                        // An amount or a date looks the same if it is typed that way.
                        Format::Auto | Format::Text => {}
                        _ if menu && !input.starts_with('=') && number(shown) == number(&input) => {
                            input = shown.into();
                        }
                        _ => {}
                    }
                    // What format the number has there stays unknown here, and is never changed.
                    (style.format, style.decimals) = (control, None);
                }
                if !input.is_empty() || style != Style::default() {
                    cells.push((col, row, input, style));
                }
            }
        }
    }

    // A format applied to an entire column can span thousands of empty rows.
    // Keep styled blanks inside the table without extending its used range.
    if rows == 0 {
        (cols, rows) = (INITIAL_COLS, INITIAL_ROWS);
    }
    // If everything in use is hidden, the empty row or column after it can be seen. Past the
    // limit there is none to show, and then nothing stays hidden.
    let away = hidden(sheet);
    let reach = |hidden: &BTreeSet<u32>, used: u32, most: u32| {
        let first = (0..most).find(|n| !hidden.contains(n));
        first.map_or(used, |n| used.max(n + 1))
    };
    rows = reach(&away[0], rows, MAX_TABLE_ROWS);
    cols = reach(&away[1], cols, MAX_TABLE_COLS);
    cells.retain(|(c, r, _, _)| *c < cols && *r < rows);
    notes.retain(|(c, r, _)| *c < cols && *r < rows);
    notes.sort_unstable_by_key(|&(c, r, _)| (c, r));
    finer.retain(|(c, r, _)| *c < cols && *r < rows);
    finer.sort_unstable_by_key(|&(c, r, _)| (c, r));
    cells.sort_unstable_by_key(|&(c, r, _, _)| (c, r));
    if !cells.is_sorted_by(|a, b| (a.0, a.1) < (b.0, b.1)) {
        return Err(INVALID);
    }
    Ok(Tab {
        id: Uuid::new_v4(),
        sheet_id: Some(id),
        name: name.clone(),
        cols,
        rows,
        freeze_row: index(&grid["frozenRowCount"])? > 0,
        freeze_col: index(&grid["frozenColumnCount"])? > 0,
        widths: widths.into_iter().filter(|(c, _)| *c < cols).collect(),
        cells,
        rules: rules(&sheet["conditionalFormats"], [cols, rows], &mut colors),
        notes,
        finer: Finer(Some(finer)),
        places: Default::default(),
    })
}

/// What Google tests a cell for, if this app can do that too.
pub(super) fn condition(condition: &Value) -> Option<(Test, Vec<String>)> {
    let kind = condition["type"].as_str()?;
    let test = match kind {
        "NUMBER_GREATER" | "DATE_AFTER" => Test::More,
        "NUMBER_GREATER_THAN_EQ" | "DATE_ON_OR_AFTER" => Test::AtLeast,
        "NUMBER_LESS" | "DATE_BEFORE" => Test::Less,
        "NUMBER_LESS_THAN_EQ" | "DATE_ON_OR_BEFORE" => Test::AtMost,
        "NUMBER_EQ" | "TEXT_EQ" | "DATE_EQ" => Test::Is,
        "NUMBER_NOT_EQ" | "TEXT_NOT_EQ" | "DATE_NOT_EQ" => Test::IsNot,
        "NUMBER_BETWEEN" | "DATE_BETWEEN" => Test::Between,
        "NUMBER_NOT_BETWEEN" | "DATE_NOT_BETWEEN" => Test::Outside,
        "TEXT_CONTAINS" => Test::Contains,
        "TEXT_NOT_CONTAINS" => Test::Lacks,
        "TEXT_STARTS_WITH" => Test::Starts,
        "TEXT_ENDS_WITH" => Test::Ends,
        "BLANK" => Test::Empty,
        "NOT_BLANK" => Test::Filled,
        _ => return None,
    };
    let values = condition["values"].as_array().into_iter().flatten();
    let values: Option<Vec<_>> = values.map(|v| v["userEnteredValue"].as_str()).collect();
    // A formula or a relative day such as today isn't known here.
    let formula = |v: &str| {
        let number = matches!(parse_literal(v).0, CellValue::Num(_));
        v.starts_with('=') || (v.starts_with('+') && !number)
    };
    let known = |v: &Vec<&str>| v.len() == test.values() && !v.iter().any(|v| formula(v));
    // Text is exactly 5 isn't about the number 5.
    let exact = kind.starts_with("TEXT_") && matches!(test, Test::Is | Test::IsNot);
    let value = |v: &&str| match exact && !v.starts_with('\'') && !words(v) {
        true => format!("'{v}"),
        false => (*v).to_owned(),
    };
    Some((test, values.filter(known)?.iter().map(value).collect()))
}

/// The rules this app has too. Those with a formula of their own or a color scale are left out.
fn rules(all: &Value, [cols, rows]: [u32; 2], colors: &mut HashMap<[u8; 3], Tint>) -> Vec<Rule> {
    let mut out = Vec::new();
    for rule in all.as_array().into_iter().flatten() {
        let Some((test, values)) = condition(&rule["booleanRule"]["condition"]) else {
            continue;
        };
        let format = &rule["booleanRule"]["format"];
        let text = &format["textFormat"];
        for range in rule["ranges"].as_array().into_iter().flatten() {
            let edge = |key: &str, most: u32| {
                let at = range[key]
                    .as_u64()
                    .map_or(u64::from(most), |at| at.min(u64::from(most)));
                at as u32
            };
            let start =
                |key: &str| range[key].as_u64().unwrap_or(0).min(u64::from(u32::MAX)) as u32;
            let (left, top) = (start("startColumnIndex"), start("startRowIndex"));
            let (right, bottom) = (edge("endColumnIndex", cols), edge("endRowIndex", rows));
            if left < right && top < bottom {
                out.push(Rule {
                    area: [left, right - 1, top, bottom - 1],
                    test,
                    values: values.clone(),
                    fill: tint(
                        &format["backgroundColorStyle"],
                        &format["backgroundColor"],
                        colors,
                    ),
                    color: tint(
                        &text["foregroundColorStyle"],
                        &text["foregroundColor"],
                        colors,
                    ),
                    bold: text["bold"] == true,
                });
            }
        }
    }
    out
}

/// Whether a formula itself holds #REF!, rather than in quoted text or a tab's name.
fn lost_reference(formula: &str) -> bool {
    let mut quote = None;
    let unquoted = formula.chars().filter(|&c| {
        match quote {
            Some(end) if c == end => quote = None,
            None if matches!(c, '"' | '\'') => quote = Some(c),
            state => return state.is_none(),
        }
        false
    });
    unquoted.collect::<String>().contains("#REF!")
}

/// Things about cells that their contents don't tell, each as columns and rows.
#[derive(Clone, Default)]
pub(super) struct Notes {
    /// The formula lost a reference in Google, even if it catches the error.
    pub(super) broken: HashSet<(u32, u32)>,
    /// Google works these out: formulas this app can't calculate, and what they spill into.
    pub(super) calculated: HashSet<(u32, u32)>,
    /// What Google shows for each formula that this app calculates too, and whether it's an error.
    pub(super) values: BTreeMap<(u32, u32), (Content, bool)>,
    /// The formulas whose place Google's value took, because they come out differently here.
    pub(super) differ: BTreeMap<(u32, u32), String>,
    /// Everything Google keeps about what a cell accepts.
    pub(super) accepts: BTreeMap<(u32, u32), Value>,
    /// How many columns and rows Google's grid has.
    pub(super) grid: (u32, u32),
    /// The rows and the columns someone hid there.
    pub(super) hidden: [BTreeSet<u32>; 2],
    /// Cells that are one there.
    pub(super) merged: Vec<Rect>,
}

/// The rows and the columns someone hid there.
pub(super) fn hidden(sheet: &Value) -> [BTreeSet<u32>; 2] {
    let mut out = <[BTreeSet<u32>; 2]>::default();
    for block in sheet["data"].as_array().into_iter().flatten() {
        let kinds = [
            ("startRow", "rowMetadata"),
            ("startColumn", "columnMetadata"),
        ];
        for (hidden, (start, kind)) in out.iter_mut().zip(kinds) {
            let first = block[start].as_u64().unwrap_or(0) as u32;
            let all = (first..).zip(block[kind].as_array().into_iter().flatten());
            hidden.extend(
                all.filter(|(_, m)| m["hiddenByUser"] == true)
                    .map(|(n, _)| n),
            );
        }
    }
    out
}

pub(super) fn notes(sheet: &Value, tab: &Tab) -> Notes {
    let size = |key: &str| {
        let size = sheet["properties"]["gridProperties"][key].as_u64();
        size.map_or(u32::MAX, |n| n as u32)
    };
    let merged = sheet["merges"].as_array().into_iter().flatten();
    let merged = merged.filter_map(|area| {
        let edge = |key: &str| Some(area[key].as_u64()? as u32);
        // What begins with the first row or column can leave that out.
        let start = |key: &str| edge(key).unwrap_or(0);
        Some(Rect::new(
            Pos::new(start("startColumnIndex"), start("startRowIndex")),
            Pos::new(
                edge("endColumnIndex")?.checked_sub(1)?,
                edge("endRowIndex")?.checked_sub(1)?,
            ),
        ))
    });
    let mut out = Notes {
        grid: (size("columnCount"), size("rowCount")),
        hidden: hidden(sheet),
        merged: merged.collect(),
        ..Notes::default()
    };
    // A formula can also return text that starts with an equals sign.
    let formula = |(_, _, input, style): &&(u32, u32, String, Style)| {
        style.format != Format::Text && input.starts_with('=')
    };
    let formulas = tab.cells.iter().filter(formula);
    let formulas: HashSet<_> = formulas.map(|cell| (cell.0, cell.1)).collect();
    for block in sheet["data"].as_array().into_iter().flatten() {
        let start = |key: &str| block[key].as_u64().unwrap_or(0) as u32;
        let rows = block["rowData"].as_array().into_iter().flatten();
        for (r, line) in (start("startRow")..).zip(rows) {
            let values = line["values"].as_array().into_iter().flatten();
            for (c, cell) in (start("startColumn")..).zip(values) {
                let (entered, at) = (&cell["userEnteredValue"], (c, r));
                let formula = entered["formulaValue"].as_str();
                if let Some(rule) = cell.get("dataValidation") {
                    out.accepts.insert(at, rule.clone());
                }
                if formula.is_some_and(lost_reference) {
                    out.broken.insert(at);
                }
                if has_value(&cell["effectiveValue"]) && formulas.contains(&at) {
                    let mut shown = cell.clone();
                    shown["userEnteredValue"] = Value::Null;
                    let mut style = style(&cell["userEnteredFormat"], &mut HashMap::new());
                    if let Ok(text) = input(&shown, &[], &mut style) {
                        let error = !shown["effectiveValue"]["errorValue"].is_null();
                        out.values.insert(at, ((text, style), error));
                    }
                }
                let spilled = !has_value(entered) && has_value(&cell["effectiveValue"]);
                if spilled || (formula.is_some() && !formulas.contains(&at)) {
                    out.calculated.insert(at);
                }
            }
        }
    }
    out
}

fn input(cell: &Value, names: &[(String, String)], style: &mut Style) -> Result<String> {
    let entered = &cell["userEnteredValue"];
    let effective = &cell["effectiveValue"];
    let mut typed = |input| {
        // The engine's Text format would turn a typed value into a string.
        if style.format == Format::Text {
            style.format = Format::Auto;
        }
        Ok(input)
    };
    // Unsupported formulas and cells spilled from arrays use Google's result.
    let mut value = entered;
    if let Some(raw) = entered.get("formulaValue") {
        if let Some(local) = formula::translate(raw.as_str().ok_or(INVALID)?, names) {
            return typed(local);
        }
        value = effective;
    } else if !has_value(entered) {
        value = effective;
    }
    if let Some(number) = value["numberValue"].as_f64() {
        return typed(number.to_string());
    }
    if let Some(flag) = value["boolValue"].as_bool() {
        return typed(if flag { "TRUE" } else { "FALSE" }.into());
    }
    // For a blank formula result (notably IFERROR with no fallback), Sheets
    // can omit both effectiveValue and formattedValue. Keep its position in
    // the used range, just as we do for an explicit empty string.
    if !has_value(value) && cell["formattedValue"].is_null() {
        return Ok(String::new());
    }
    let text = value["stringValue"]
        .as_str()
        .or_else(|| cell["formattedValue"].as_str())
        .or_else(|| value["errorValue"]["type"].as_str().map(error_text))
        .ok_or(INVALID_CELL)?;
    // Sheets strips the escaping apostrophe. Keep literal inputs (including
    // formula-looking strings and leading zeros) intact in the editor too.
    if text.starts_with(['=', '\''])
        || matches!(
            parse_literal(text).0,
            CellValue::Num(_) | CellValue::Bool(_)
        )
    {
        style.format = Format::Text;
    }
    Ok(text.to_owned())
}

fn error_text(kind: &str) -> &'static str {
    match kind {
        "NULL_VALUE" => "#NULL!",
        "DIVIDE_BY_ZERO" => "#DIV/0!",
        "VALUE" => "#VALUE!",
        "REF" => "#REF!",
        "NAME" => "#NAME?",
        "NUM" => "#NUM!",
        "N_A" => "#N/A",
        "LOADING" => "Loading…",
        _ => "#ERROR!",
    }
}

/// A checkbox or a list of choices.
fn control(condition: &Value) -> Option<Format> {
    let values = condition["values"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let choices = values.iter().map(|v| v["userEnteredValue"].as_str());
    match condition["type"].as_str()? {
        // With values, something else than TRUE and FALSE stands for on and off.
        "BOOLEAN" if values.is_empty() => Some(Format::Checkbox),
        "ONE_OF_LIST" => {
            let choices: Vec<_> = choices.collect::<Option<_>>()?;
            let fits = !choices.is_empty() && !choices.iter().any(|c| c.contains('\n'));
            fits.then(|| Format::Menu(Pattern::new(&choices.join("\n"))))
        }
        _ => None,
    }
}

pub(super) fn style(v: &Value, colors: &mut HashMap<[u8; 3], Tint>) -> Style {
    if v.is_null() {
        return Style::default();
    }
    let number = &v["numberFormat"];
    let pattern = number["pattern"].as_str().unwrap_or_default();
    let (format, decimals) = number_format(number["type"].as_str(), pattern);
    let text = &v["textFormat"];
    let fill = tint(&v["backgroundColorStyle"], &v["backgroundColor"], colors);
    let color = tint(
        &text["foregroundColorStyle"],
        &text["foregroundColor"],
        colors,
    );
    Style {
        control: None,
        borders: Default::default(),
        format,
        decimals,
        bold: text["bold"] == true,
        italic: text["italic"] == true,
        underline: text["underline"] == true,
        strike: text["strikethrough"] == true,
        size: text["fontSize"].as_f64().and_then(looks::from_google),
        align: match v["horizontalAlignment"].as_str() {
            Some("LEFT") => Some(HAlign::Left),
            Some("CENTER") => Some(HAlign::Center),
            Some("RIGHT") => Some(HAlign::Right),
            _ => None,
        },
        color,
        fill,
        wrap: v["wrapStrategy"] == "WRAP",
        valign: match v["verticalAlignment"].as_str() {
            Some("TOP") => Some(VAlign::Top),
            Some("MIDDLE") => Some(VAlign::Middle),
            Some("BOTTOM") => Some(VAlign::Bottom),
            _ => None,
        },
    }
}

/// A number format with its decimals: a common one if it looks the same, or else the pattern.
pub(super) fn number_format(kind: Option<&str>, pattern: &str) -> (Format, Option<u8>) {
    let common = match kind {
        Some("NUMBER") => Format::Number,
        Some("CURRENCY") => Format::Currency,
        Some("PERCENT") => Format::Percent,
        Some("DATE" | "DATE_TIME") => Format::Date,
        Some("TEXT") => return (Format::Text, None),
        Some("TIME") if pattern.is_empty() => {
            return (Format::Custom(Pattern::new("h:mm:ss am/pm")), None);
        }
        _ => Format::Auto,
    };
    if pattern.is_empty() || kind.is_none() {
        return (common, None);
    }
    if ["mmm d, yyyy", "mmm d, yyyy h:mm am/pm"].contains(&pattern) {
        return (Format::Date, None);
    }
    // 0.00 has two decimals, 0.0# has a way of its own.
    let places = |number: &str, start: &str| {
        let rest = number.strip_prefix(start)?;
        let zeros = rest.strip_prefix('.').filter(|zeros| !zeros.is_empty());
        let zeros = zeros.or(rest.is_empty().then_some(""))?;
        let few = zeros.len() <= 10 && zeros.bytes().all(|b| b == b'0');
        few.then_some(zeros.len() as u8)
    };
    let dollars = ["\"$\"", "[$$]", "[$$-409]", "\\$", "$"];
    let dollars = dollars.iter().find_map(|sign| pattern.strip_prefix(sign));
    let shapes = [
        (Format::Number, places(pattern, "#,##0")),
        (
            Format::Currency,
            dollars.and_then(|number| places(number, "#,##0")),
        ),
        (
            Format::Percent,
            pattern
                .strip_suffix('%')
                .and_then(|number| places(number, "0")),
        ),
    ];
    let known = shapes.into_iter().find(|(_, places)| places.is_some());
    known.unwrap_or_else(|| (Format::Custom(Pattern::new(pattern)), None))
}

/// A color as Google keeps it: red, green and blue.
pub(super) fn rgb(style: &Value, legacy: &Value) -> Option<[u8; 3]> {
    let rgb = style.get("rgbColor").unwrap_or(legacy);
    let there = rgb.is_object() && rgb["alpha"].as_f64() != Some(0.0);
    let part = |c| (rgb[c].as_f64().unwrap_or(0.0) * 255.0).round() as u8;
    there.then(|| ["red", "green", "blue"].map(part))
}

/// The color here that is nearest to one from Google, or from a script.
pub(in crate::canvas) fn nearest(rgb: u32) -> Tint {
    let [_, red, green, blue] = rgb.to_be_bytes();
    let tints = [Tint::Black, Tint::White].into_iter();
    let distance = |tint: &Tint| {
        let [_, r, g, b] = tint.fixed().unwrap().to_be_bytes();
        let away = [(red, r), (green, g), (blue, b)];
        away.map(|(a, b)| u32::from(a.abs_diff(b)).pow(2))
            .iter()
            .sum::<u32>()
    };
    tints.chain(Tint::shades()).min_by_key(distance).unwrap()
}

// Resolve repeated RGB colors to the nearest Tables palette entry once per tab.
fn tint(style: &Value, legacy: &Value, colors: &mut HashMap<[u8; 3], Tint>) -> Option<Tint> {
    let key = rgb(style, legacy)?;
    let [red, green, blue] = key;
    let tint = colors.entry(key);
    Some(*tint.or_insert_with(|| nearest(u32::from_be_bytes([0, red, green, blue]))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tab(data: Value) -> Result<Tab> {
        let sheet = json!({
            "properties":{"title":" East ","sheetId":46,"gridProperties":{"frozenRowCount":2}},
            "data":data
        });
        read(&sheet, &[(" East ".into(), "East".into())])
    }

    #[test]
    fn offsets_keep_sparse_coordinates_and_order_without_padding_to_the_grid_size() {
        let t = tab(json!([
            {"startRow":7,"startColumn":2,"columnMetadata":[{"pixelSize":155},{"pixelSize":90}],
             "rowData":[{"values":[{"userEnteredValue":{"numberValue":0.15},
                "userEnteredFormat":{"numberFormat":{"type":"PERCENT","pattern":"0.00%"},
                    "textFormat":{"bold":true,"italic":true,"foregroundColorStyle":{"rgbColor":{}}},
                    "horizontalAlignment":"RIGHT","backgroundColor":{"red":1,"green":1,"blue":1}}
             }]}]},
            {"rowData":[{"values":[{"userEnteredFormat":{"textFormat":{"bold":true,"underline":true,"strikethrough":true,"fontSize":20}}},
                                    {"effectiveValue":{"boolValue":false}}]}]},
            {"startRow":99,"rowData":[{"values":[{"userEnteredFormat":{"textFormat":{"bold":true}}}]}]}
        ])).unwrap();
        assert_eq!(t.sheet_id, Some(46));
        assert_eq!(t.name, "East");
        assert!(t.freeze_row && !t.freeze_col);
        assert_eq!((t.cols, t.rows), (3, 8));
        assert_eq!(t.widths, [(2, 155.0)]);
        assert_eq!(t.cells.len(), 3);
        let first = &t.cells[0].3;
        assert!(t.cells[0].2.is_empty() && first.bold && first.underline && first.strike);
        assert_eq!(first.points(), 26);
        assert_eq!(t.cells[1], (1, 0, "FALSE".into(), Style::default()));
        let expected = Style {
            bold: true,
            italic: true,
            format: Format::Percent,
            decimals: Some(2),
            align: Some(HAlign::Right),
            color: Some(Tint::Black),
            fill: Some(Tint::White),
            ..Style::default()
        };
        assert_eq!(t.cells[2], (2, 7, "0.15".into(), expected));
    }

    #[test]
    fn formulas_and_literals_keep_distinct_meanings() {
        let t = tab(json!([{"rowData":[{"values":[
            {"userEnteredValue":{"formulaValue":"=1+1"},"effectiveValue":{"numberValue":2}},
            {"userEnteredValue":{"formulaValue":"=UNKNOWNFUNC()"},"effectiveValue":{"numberValue":123.5},"formattedValue":"$123.50"},
            {"userEnteredValue":{"stringValue":"=1+1"}},
            {"userEnteredValue":{"stringValue":"0012"}},
            {"userEnteredValue":{"stringValue":"TRUE"}},
            {"userEnteredValue":{"stringValue":"'hello"}},
            {"effectiveValue":{"errorValue":{"type":"REF"}},"formattedValue":"#REF!"}
        ]}]}])).unwrap();
        assert_eq!(t.cells[0].2, "=1+1");
        assert_ne!(t.cells[0].3.format, Format::Text);
        assert_eq!(t.cells[1].2, "123.5");
        for (cell, value) in t.cells[2..6].iter().zip(["=1+1", "0012", "TRUE", "'hello"]) {
            assert_eq!(cell.2, value);
            assert_eq!(cell.3.format, Format::Text);
        }
        assert_eq!(t.cells[6].2, "#REF!");
    }

    #[test]
    fn empty_tabs_are_editable_but_populated_overflow_is_never_truncated() {
        let sheet = json!({"properties":{"title":"Empty"}});
        let names = [("Empty".into(), "Empty".into())];
        let t = read(&sheet, &names).unwrap();
        assert_eq!(t.sheet_id, Some(0));
        assert_eq!((t.cols, t.rows), (INITIAL_COLS, INITIAL_ROWS));
        assert_ne!(t.id, read(&sheet, &names).unwrap().id);
        let at = |x, y| {
            tab(json!([{"startColumn":x, "startRow":y,
                "rowData":[{"values":[{"effectiveValue":{"numberValue":0}}]}]
            }]))
        };
        assert_eq!(at(MAX_TABLE_COLS, 0), Err(TOO_LARGE.as_str()));
        assert_eq!(at(0, MAX_TABLE_ROWS), Err(TOO_LARGE.as_str()));
        assert!(at(MAX_TABLE_COLS - 1, MAX_TABLE_ROWS - 1).is_ok());
        assert_eq!(tab(json!([{"startRow":-1}])), Err(INVALID));
        assert_eq!(tab(json!([{"rowData":{}}])), Err(INVALID));
    }

    #[test]
    fn blank_formula_results_and_sparse_grids_preserve_neighbor_coordinates() {
        let t = tab(json!([
            {"rowData":[null,{"values":[
                null,
                {"userEnteredValue":{},"effectiveValue":{"numberValue":7}},
                {"userEnteredValue":{"formulaValue":"=IFERROR(GOOGLEFINANCE(A1))"}},
                {"effectiveValue":{"errorValue":{"type":"N_A"}}},
                {"userEnteredValue":{"formulaValue":"=UNKNOWN()"},"effectiveValue":{}},
                {"userEnteredValue":{},"effectiveValue":{}}
            ]}]},
            {"startRow":MAX_TABLE_ROWS, "rowData":[{"values":[{"effectiveValue":{}}]}]}
        ]))
        .unwrap();
        assert_eq!((t.cols, t.rows), (5, 2));
        assert_eq!(
            t.cells,
            [
                (1, 1, "7".into(), Style::default()),
                (3, 1, "#N/A".into(), Style::default()),
            ]
        );
    }

    #[test]
    fn malformed_values_and_overlapping_blocks_are_rejected() {
        let block = json!({"rowData":[{"values":[{"userEnteredValue":{"numberValue":1}}]}]});
        assert_eq!(tab(json!([block, block])), Err(INVALID));
        let malformed = json!({"userEnteredValue":{"numberValue":"bad"}});
        assert_eq!(
            tab(json!([{"rowData":[{"values":[malformed]}]}])),
            Err(INVALID_CELL)
        );
        let chart = json!({"properties":{"title":"Chart","sheetType":"OBJECT"}});
        assert!(read(&chart, &[("Chart".into(), "Chart".into())]).is_err());
    }
}
