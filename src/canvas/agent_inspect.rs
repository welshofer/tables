use super::*;

const EXAMPLES: &[(&str, &str, &str)] = &[
    ("SUM", "Math", "=SUM(A1:A5)"),
    ("AVERAGE", "Statistics", "=AVERAGE(A1:A5)"),
    ("COUNT", "Statistics", "=COUNT(A1:A5)"),
    ("MAX", "Math", "=MAX(A1:A5)"),
    ("MIN", "Math", "=MIN(A1:A5)"),
    ("ROUND", "Math", "=ROUND(1.234,2)"),
    ("ABS", "Math", "=ABS(-5)"),
    ("IF", "Logic", "=IF(A1>0,\"Yes\",\"No\")"),
    ("IFERROR", "Logic", "=IFERROR(1/0,0)"),
    ("AND", "Logic", "=AND(A1>0,B1>0)"),
    ("OR", "Logic", "=OR(A1>0,B1>0)"),
    ("COUNTIF", "Statistics", "=COUNTIF(A1:A5,\">2\")"),
    ("SUMIF", "Math", "=SUMIF(A1:A5,\">2\",B1:B5)"),
    ("VLOOKUP", "Lookup", "=VLOOKUP(2,A1:B5,2,FALSE)"),
    ("XLOOKUP", "Lookup", "=XLOOKUP(2,A1:A5,B1:B5)"),
    ("INDEX", "Lookup", "=INDEX(A1:B5,2,2)"),
    ("MATCH", "Lookup", "=MATCH(2,A1:A5,0)"),
    ("LEN", "Text", "=LEN(\"hello\")"),
    ("LEFT", "Text", "=LEFT(\"hello\",2)"),
    ("RIGHT", "Text", "=RIGHT(\"hello\",2)"),
    ("CONCAT", "Text", "=CONCAT(\"Hello\",\" \",\"World\")"),
    ("FIND", "Text", "=FIND(\"e\",\"hello\")"),
    ("DATE", "Dates", "=DATE(2026,3,1)"),
    ("TODAY", "Dates", "=TODAY()"),
    ("YEAR", "Dates", "=YEAR(DATE(2026,3,1))"),
    ("MONTH", "Dates", "=MONTH(DATE(2026,3,1))"),
    ("DAY", "Dates", "=DAY(DATE(2026,3,1))"),
    ("STDEV", "Statistics", "=STDEV(A1:A5)"),
    ("NORM.DIST", "Statistics", "=NORM.DIST(0,0,1,TRUE)"),
    ("PMT", "Finance", "=PMT(0.05/12,12,1000)"),
    ("NPV", "Finance", "=NPV(0.1,-100,60,60)"),
    ("CONVERT", "Engineering", "=CONVERT(1,\"m\",\"ft\")"),
    ("BASE", "Engineering", "=BASE(10,2)"),
];

pub(super) fn tools() -> Vec<Json> {
    vec![
        mcp::tool(
            "check_formula",
            "Evaluate a proposed formula at a cell without writing, recording undo or recalculating the real canvas. Uses the current calculation time. References lists direct ranges, not an execution trace. Plain Text cells are evaluated as Automatic with a warning.",
            true,
            &["table", "cell", "formula"],
            json!({
                "table": {"type": "string"}, "cell": {"type": "string", "description": "One existing source cell, such as B2; derived pivot cells cannot be written."},
                "formula": {"type": "string", "maxLength": 8000, "description": "Begin with =; at most 8,000 UTF-8 bytes. Volatile results may change when written."}
            }),
        ),
        mcp::tool(
            "find_cells",
            "Find displayed text, underlying numbers or formula text in a table or canvas, including hidden cells. Nothing changes. Text is case-insensitive; numbers use spreadsheet comparison. Results are bounded.",
            true,
            &["query"],
            json!({
                "table": {"type": "string"}, "canvas": {"type": "string", "description": "Default: the open canvas. Give table or canvas, not both."},
                "query": {"type": ["string", "number"]}, "in": {"enum": ["values", "formulas"], "description": "Default: values. Formulas requires a text query."},
                "exact": {"type": "boolean", "description": "Match all the text. Default: false."},
                "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "Default: 100."}
            }),
        ),
        mcp::tool(
            "describe_functions",
            "Describe the supported common-function catalogue by name or topic, with the app’s arguments and a working example. Omit both to list this catalogue; other functions remain available in the app’s function picker.",
            true,
            &[],
            json!({
                "name": {"enum": EXAMPLES.iter().map(|e| e.0).collect::<Vec<_>>()},
                "topic": {"enum": ["Math", "Statistics", "Logic", "Lookup", "Text", "Dates", "Finance", "Engineering"]}
            }),
        ),
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Formula {
    table: String,
    cell: String,
    formula: String,
}

pub(super) fn check(s: &Canvas, a: Formula) -> Reply {
    if !a.formula.starts_with('=') || a.formula.len() > 8000 {
        return Err("Begin a formula with = and keep it within 8,000 bytes.".into());
    }
    let (p, i) = find(s, &a.table)?;
    let project = &s.projects[p];
    let address = parse::address(&a.cell)
        .filter(|r| r.end.is_none() && r.start.col.is_some() && r.start.row.is_some())
        .ok_or("Choose one cell, such as B2.")?;
    let at = Pos::new(address.start.col.unwrap().at, address.start.row.unwrap().at);
    if project.tables[i].clamp(at) != at {
        return Err("Choose a cell inside the table.".into());
    }
    if project.tables[i].pivot.is_some() {
        return Err("Choose a source table, not a derived pivot table.".into());
    }
    let mut next = Project::bare(project.id, project.name.clone(), project.tables.clone());
    next.charts = project.charts.clone();
    (next.active, next.far) = (project.active, project.far);
    let mut was_text = next.tables[i].sheet.style(at).format == Format::Text;
    enter_block(
        &mut next,
        i,
        Rect::cell(at),
        &vec![vec![json!(a.formula)]],
        false,
    );
    was_text |= next.tables[i].sheet.style(at).format == Format::Text;
    if was_text {
        let mut cell = next.tables[i].sheet.cell(at).cloned().unwrap_or_default();
        cell.style.format = Format::Auto;
        cell.input = a.formula.as_str().into();
        next.tables[i].sheet.put(at, cell);
    }
    next.results.at(project.results.moment(), &next.tables);
    next.refresh();
    let (tables, results) = (&next.tables, &next.results);
    let (value, format) = (results.value(i, at), results.format(i, at));
    let references: Vec<_> = names::references(&a.formula).into_iter().map(|r| {
        match r.target(&tables, i) {
            Some((i, range)) => json!({"table": tables[i].id, "name": tables[i].name, "range": range.to_string()}),
            None => json!({"reference": &a.formula[r.span], "error": "The table or range does not exist."}),
        }
    }).collect();
    let mut out = json!({"table": tables[i].id, "cell": at.to_string(), "formula": a.formula,
        "value": plain(&value, format), "display": results.display(i, at), "format": format, "references": references});
    if let Value::Err(e) = value {
        out["error"] = json!({"code": e.text(), "explanation": e.explain()});
        if let Some((source, cell)) = results.error_source(tables, i, at, e) {
            out["error"]["source"] = json!({
                "table": tables[source].id, "name": tables[source].name, "cell": cell.to_string()
            });
        }
        let unknown = unknown_functions(&a.formula);
        if !unknown.is_empty() {
            out["error"]["unknown_functions"] = json!(unknown);
        }
    }
    // Totals leave out text without a word, so a number that is text makes them wrong.
    let mut text = vec![];
    for r in names::references(&a.formula) {
        let Some((i, range)) = r.target(&tables, i) else {
            continue;
        };
        let first = u32::from(tables[i].sheet.header).max(range.min.row);
        let rows = Rect::new(Pos::new(range.min.col, first), range.max);
        let cells: Vec<_> = tables[i]
            .sheet
            .cells()
            .range(rows.min..=rows.max)
            .map(|(at, _)| *at)
            .filter(|at| rows.contains(*at))
            .take(5_000)
            .collect();
        let number = |at: &Pos| matches!(results.value(i, *at), Value::Num(_));
        if first <= range.max.row && cells.iter().any(number) {
            let words = cells
                .iter()
                .filter(|at| matches!(results.value(i, **at), Value::Text(t) if !t.is_empty()));
            text.extend(words.map(|at| names::qualifier(&tables[i].name) + &at.to_string()));
        }
    }
    if !text.is_empty() {
        text.truncate(20);
        out["text_among_numbers"] = json!(text);
    }
    if was_text {
        out["warning"] = json!(
            "This cell uses or inherits Plain Text. Set its format before writing a formula."
        );
    }
    Ok(out)
}

/// Names before a bracket that are no function of the app, such as SUMM.
fn unknown_functions(formula: &str) -> Vec<String> {
    let mut out = vec![];
    // Every other part is inside quotation marks.
    for part in formula.split('"').step_by(2) {
        for (i, _) in part.match_indices('(') {
            let name: String = part[..i]
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'))
                .collect();
            let name: String = name.chars().rev().collect::<String>().to_uppercase();
            let known = calc::functions().any(|f| f.name == name);
            if name.starts_with(|c: char| c.is_ascii_alphabetic()) && !known && !out.contains(&name)
            {
                out.push(name);
            }
        }
    }
    out
}

#[derive(Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
enum In {
    #[default]
    Values,
    Formulas,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Find {
    #[serde(default, deserialize_with = "given")]
    table: Option<String>,
    #[serde(default, deserialize_with = "given")]
    canvas: Option<String>,
    query: Json,
    #[serde(default, rename = "in")]
    within: In,
    #[serde(default)]
    exact: bool,
    #[serde(default = "limit")]
    limit: usize,
}

fn limit() -> usize {
    100
}
fn given<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

pub(super) fn search(s: &Canvas, a: Find) -> Reply {
    if a.table.is_some() && a.canvas.is_some() {
        return Err("Give table or canvas, not both.".into());
    }
    if !(1..=200).contains(&a.limit) {
        return Err("Choose a limit from 1 to 200.".into());
    }
    let number = a.query.as_f64();
    let text = a.query.as_str().map(str::to_lowercase);
    if number.is_none() && text.as_ref().is_none_or(String::is_empty) {
        return Err("Give nonempty text or a number to find.".into());
    }
    if number.is_some() && a.within == In::Formulas {
        return Err("Use text to find formulas.".into());
    }
    let tables = match &a.table {
        Some(name) => vec![find(s, name)?],
        None => {
            let p = canvas(s, a.canvas.as_deref())?;
            (0..s.projects[p].tables.len()).map(|i| (p, i)).collect()
        }
    };
    let mut matches = vec![];
    let mut count = 0;
    for (p, i) in tables {
        let project = &s.projects[p];
        let t = &project.tables[i];
        for (at, cell) in t.sheet.cells() {
            if t.clamp(*at) != *at {
                continue;
            }
            let found = if let Some(n) = number {
                let value = project.results.value(i, *at);
                matches!(value, Value::Num(_)) && value.compare(&Value::Num(n)).is_eq()
            } else {
                let shown = if a.within == In::Formulas {
                    if !cell.is_formula() {
                        continue;
                    }
                    cell.input.to_lowercase()
                } else {
                    project.results.display(i, *at).to_lowercase()
                };
                let needle = text.as_deref().unwrap();
                if a.exact {
                    shown == needle
                } else {
                    shown.contains(needle)
                }
            };
            if found {
                count += 1;
                if matches.len() < a.limit {
                    matches.push(json!({"canvas": project.id, "table": t.id, "name": t.name,
                        "cell": at.to_string(), "display": project.results.display(i, *at),
                        "input": cell.input.as_ref(), "hidden": !t.visible(*at)}));
                }
            }
        }
    }
    Ok(json!({"matches": matches, "more": count - matches.len()}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Describe {
    name: Option<String>,
    topic: Option<String>,
}

pub(super) fn describe(a: Describe) -> Reply {
    if a.name.is_some() && a.topic.is_some() {
        return Err("Give a function name or a topic, not both.".into());
    }
    let functions: Vec<_> = EXAMPLES.iter().filter(|e| a.name.as_deref().is_none_or(|name| name == e.0)
        && a.topic.as_deref().is_none_or(|topic| topic == e.1)).map(|e| {
            let f = calc::functions().find(|f| f.name == e.0).expect("catalogue function");
            json!({"name": f.name, "arguments": f.args, "description": f.help, "topic": e.1, "example": e.2})
        }).collect();
    Ok(json!({"functions": functions}))
}
