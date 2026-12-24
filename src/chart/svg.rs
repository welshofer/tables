//! Export the series, not the visible portion of the inspector.

use std::fmt::Write;

use super::{App, bars, line_points, value};

// User strings only appear in text nodes. Keep XML control characters out, too.
fn xml(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{fffe}' | '\u{ffff}' => out.push(' '),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn caption(text: &str, width: f32) -> String {
    let mut room = width;
    for (i, c) in text.char_indices() {
        room -= crate::theme::text_width(c.encode_utf8(&mut [0; 4]), true);
        if room < 0.0 {
            return format!("{}…", xml(&text[..i]));
        }
    }
    xml(text)
}

impl App {
    pub fn chart_svg(&self) -> Result<String, &'static str> {
        let range = self.chart_range();
        let series = bars(self, range)?;
        let title = if self.doc().title.is_empty() {
            "Untitled"
        } else {
            &self.doc().title
        };
        let kind = if self.chart_line { "Line" } else { "Bar" };
        let top = if self.chart_line { 340 } else { 100 };
        let height = top + 42 * series.len() + 24;
        let mut out = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="{height}" viewBox="0 0 800 {height}" role="img">
<title>{} · {kind} chart of {range}</title>
<rect width="800" height="{height}" rx="20" fill="#ffffff"/>
<g font-family="system-ui, sans-serif" fill="#202427">
<text x="32" y="44" font-size="23" font-weight="700">{}</text>
<text x="32" y="70" font-size="14" fill="#52605b">{kind} chart · {range}</text>
"##,
            xml(title),
            caption(title, 390.0)
        );
        let numbers: Vec<_> = std::iter::once(0.0)
            .chain(series.iter().map(|b| b.amount))
            .collect();
        let scale = value::heights(&numbers);
        let zero = 268.0 + scale[0] * 330.0;
        if self.chart_line {
            let points = line_points(&numbers[1..], 740.0, 218.0);
            out.push_str(
                r##"<g transform="translate(30 92)">
<path d="M6 8H734M6 109H734M6 210H734" fill="none" stroke="#dde6e1"/>
<polyline fill="none" stroke="#14814e" stroke-width="3" stroke-linejoin="round" points=""##,
            );
            for [x, y] in &points {
                write!(out, "{x:.2},{y:.2} ").unwrap();
            }
            out.push_str("\"/>");
            for [x, y] in points {
                write!(out, r##"<circle cx="{x:.2}" cy="{y:.2}" r="4" fill="white" stroke="#14814e" stroke-width="2"/>"##).unwrap();
            }
            out.push_str("</g>\n");
        }
        for (i, bar) in series.iter().enumerate() {
            let y = top + 42 * i;
            let shown = self.calc.display(self.sheet(), bar.pos);
            let ink = if bar.amount < 0.0 {
                "#8145ad"
            } else {
                "#14814e"
            };
            writeln!(
                out,
                r##"<g transform="translate(0 {y})" font-size="14">
<title>{}: {}</title>
<path d="M32 0H768" stroke="#e7ece9"/>
<text x="32" y="26">{}</text>
<text x="768" y="26" text-anchor="end" font-weight="600">{}</text>"##,
                xml(&bar.label),
                xml(&shown),
                caption(&bar.label, if self.chart_line { 460.0 } else { 195.0 }),
                caption(&shown, 134.0)
            )
            .unwrap();
            if !self.chart_line {
                let end = 268.0 + scale[i + 1] * 330.0;
                let x = end.min(zero);
                let width = (end - zero).abs();
                writeln!(
                    out,
                    r##"<rect x="268" y="14" width="330" height="14" rx="5" fill="#eff3f1"/>
<rect x="{x:.2}" y="14" width="{width:.2}" height="14" rx="5" fill="{ink}"/>
<path d="M{zero:.2} 10v22" stroke="#63716c"/>"##
                )
                .unwrap();
            }
            out.push_str("</g>\n");
        }
        out.push_str("</g></svg>\n");
        Ok(out)
    }
}
