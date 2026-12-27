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
    parse(text, sep, (usize::MAX, usize::MAX)).0
}

#[cfg(not(target_arch = "wasm32"))]
pub fn file(bytes: &[u8], sep: char) -> Result<Vec<Vec<String>>, &'static str> {
    use super::refs::{MAX_COLS, MAX_ROWS};

    let rows = within(bytes, sep, (MAX_COLS as usize, MAX_ROWS as usize))?;
    if rows.len() > MAX_ROWS as usize || rows.iter().any(|r| r.len() > MAX_COLS as usize) {
        return Err("The file is larger than 702 columns or 100,000 rows.");
    }
    Ok(rows)
}

/// Reads a file, but stops as soon as it has more columns or rows than these.
#[cfg(not(target_arch = "wasm32"))]
pub fn within(
    bytes: &[u8],
    sep: char,
    most: (usize, usize),
) -> Result<Vec<Vec<String>>, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "Save the file as UTF-8 and try again.")?;
    let (text, sep) = if sep == ',' {
        csv_separator(text.strip_prefix('\u{feff}').unwrap_or(text), most)
    } else {
        (text, sep)
    };
    checked(text, sep, most)
}

/// Reads an explicit delimiter without interpreting cell text as a separator directive.
#[cfg(not(target_arch = "wasm32"))]
pub fn checked(
    text: &str,
    sep: char,
    most: (usize, usize),
) -> Result<Vec<Vec<String>>, &'static str> {
    let (rows, quoted) = parse(text, sep, most);
    if quoted {
        return Err("A quoted field is missing its closing quote.");
    }
    Ok(rows)
}

#[cfg(not(target_arch = "wasm32"))]
fn csv_separator(text: &str, most: (usize, usize)) -> (&str, char) {
    let Some(end) = text.find(['\r', '\n']) else {
        return (text, ',');
    };
    let header = &text[..end];
    let rest = text[end..].strip_prefix("\r\n").unwrap_or(&text[end + 1..]);
    if let [s, e, p, b'=', delimiter @ (b';' | b',' | b'\t' | b'|')] = *header.as_bytes()
        && [s, e, p].eq_ignore_ascii_case(b"sep")
    {
        return (rest, delimiter as char);
    }
    // Don't infer a delimiter from punctuation in just one field or a multiline quote.
    if header.contains(';') && !header.contains(',') {
        let second = rest.split(['\r', '\n']).next().unwrap_or_default();
        let columns = |line: &str| {
            let (rows, quoted) = parse(line, ';', most);
            if quoted { 0 } else { rows[0].len() }
        };
        let n = columns(header);
        if n > 1 && columns(second) == n {
            return (text, ';');
        }
    }
    (text, ',')
}

fn parse(text: &str, sep: char, most: (usize, usize)) -> (Vec<Vec<String>>, bool) {
    let mut rows = vec![vec![String::new()]];
    let mut chars = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .chars()
        .peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        if rows.len() > most.1 || rows.last().is_some_and(|row| row.len() > most.0) {
            return (rows, false);
        }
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
    (rows, quoted)
}
