//! CSV files and the tab-separated text spreadsheets exchange through the clipboard.

use super::{Pos, Rect};

fn field(out: &mut String, cell: &str, sep: char) {
    if cell.contains([sep, '"', '\n', '\r']) {
        out.push('"');
        out.push_str(&cell.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(cell);
    }
}

/// Write the separators for a rectangular grid, formatting only occupied cells.
pub fn write_grid(
    r: Rect,
    filled: &mut [Pos],
    sep: char,
    display: impl Fn(Pos) -> String,
) -> String {
    filled.sort_unstable_by_key(|p| (p.row, p.col));
    let mut out = String::with_capacity((r.rows() * r.cols()) as usize);
    let mut at = r.min;
    for (p, cell) in filled
        .iter()
        .map(|&p| (p, Some(display(p))))
        .chain(std::iter::once((r.max, None)))
    {
        while at.row < p.row {
            out.extend(std::iter::repeat_n(sep, (r.max.col - at.col) as usize));
            out.push('\n');
            at.row += 1;
            at.col = r.min.col;
        }
        out.extend(std::iter::repeat_n(sep, (p.col - at.col) as usize));
        if let Some(cell) = cell {
            field(&mut out, &cell, sep);
        }
        at = p;
    }
    out
}

pub fn write(rows: impl IntoIterator<Item = Vec<String>>, sep: char) -> String {
    let mut out = String::new();
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        for (j, cell) in row.iter().enumerate() {
            if j > 0 {
                out.push(sep);
            }
            field(&mut out, cell, sep);
        }
    }
    out
}

/// Reads quoted fields, any line ending, and one trailing newline.
pub fn read(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = vec![vec![String::new()]];
    let mut chars = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .chars()
        .peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        let row = rows.last_mut().expect("starts with a row");
        let cell = row.last_mut().expect("rows start with a cell");
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            c if quoted => cell.push(c),
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                if chars.peek().is_some() {
                    rows.push(vec![String::new()]);
                }
            }
            c if c == sep => row.push(String::new()),
            c => cell.push(c),
        }
    }
    rows
}
