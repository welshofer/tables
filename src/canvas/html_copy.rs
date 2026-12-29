//! A plain-text clipboard keeps an HTML table beside it for document apps.

use super::Project;
use crate::engine::{
    Pos, Value,
    sheet::{HAlign, VAlign},
};
use crate::theme::theme;
use rune::Color;
use std::fmt::Write;

fn color(c: Color) -> String {
    let byte = |v: f32| {
        let v = if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", byte(c.r), byte(c.g), byte(c.b))
}

fn escape(out: &mut String, text: &str) -> Option<()> {
    let mut previous_cr = false;
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\r' => out.push_str("<br>"),
            '\n' if !previous_cr => out.push_str("<br>"),
            '\n' => {}
            c => out.push(c),
        }
        previous_cr = c == '\r';
        if out.len() > rune::clipboard::MAX_FORMAT_BYTES {
            return None;
        }
    }
    Some(())
}

impl Project {
    pub(super) fn tables_html(&self, selected: &[usize]) -> Option<String> {
        selected.iter().try_fold(String::new(), |mut out, &i| {
            let t = &self.tables[i];
            let html = self.table_html(
                i,
                &t.visible_cols().collect::<Vec<_>>(),
                &t.visible_rows().collect::<Vec<_>>(),
            )?;
            if out.len() + html.len() + 4 > rune::clipboard::MAX_FORMAT_BYTES {
                return None;
            }
            if !out.is_empty() {
                out.push_str("<br>");
            }
            out.push_str(&html);
            Some(out)
        })
    }

    pub(super) fn table_html(&self, i: usize, columns: &[u32], rows: &[u32]) -> Option<String> {
        let t = &self.tables[i];
        let paper = theme(false, false);
        let mut out = String::from("<table style=\"border-collapse:collapse\"><tbody>");
        for (n, &r) in rows.iter().enumerate() {
            out.push_str("<tr>");
            for (k, &c) in columns.iter().enumerate() {
                let area = t.area(Pos::new(c, r));
                let go_on = |list: &[u32], last| list.iter().take_while(|n| **n <= last).count();
                let before = |list: &[u32], n: usize, first| n > 0 && list[n - 1] >= first;
                if before(columns, k, area.min.col) || before(rows, n, area.min.row) {
                    continue;
                }
                let spans = [
                    ("colspan", go_on(&columns[k..], area.max.col)),
                    ("rowspan", go_on(&rows[n..], area.max.row)),
                ];
                let at = area.min;
                let s = t.sheet.style(at);
                let heading = (t.sheet.header && r == 0) || (t.header_col && c == 0);
                let tag = if heading { "th" } else { "td" };
                let align = match s.align {
                    Some(HAlign::Left) => "left",
                    Some(HAlign::Center) => "center",
                    Some(HAlign::Right) => "right",
                    None => match self.results.value(i, at) {
                        Value::Num(_) => "right",
                        Value::Bool(_) => "center",
                        _ => "left",
                    },
                };
                let valign = match s.valign {
                    Some(VAlign::Top) => "top",
                    Some(VAlign::Middle) => "middle",
                    _ => "bottom",
                };
                let ink = s
                    .color
                    .map_or_else(|| paper.text_on(s.fill), |c| paper.ink(c));
                let weight = if s.bold || heading || t.is_footer(r) {
                    700
                } else {
                    400
                };
                let italic = if s.italic { "italic" } else { "normal" };
                let mut decoration = Vec::new();
                if s.underline {
                    decoration.push("underline");
                }
                if s.strike {
                    decoration.push("line-through");
                }
                let decoration = if decoration.is_empty() {
                    "none".into()
                } else {
                    decoration.join(" ")
                };
                write!(out, "<{tag} style=\"padding:4px 8px;white-space:pre-wrap;font-size:{}pt;font-weight:{weight};font-style:{italic};text-decoration:{decoration};text-align:{align};vertical-align:{valign};color:{}",
                    s.points(), color(ink)).ok()?;
                if let Some(fill) = s.fill {
                    write!(out, ";background-color:{}", color(paper.fill(fill))).ok()?;
                }
                out.push('"');
                for (name, n) in spans.into_iter().filter(|(_, n)| *n > 1) {
                    write!(out, " {name}=\"{n}\"").ok()?;
                }
                out.push('>');
                escape(&mut out, &self.shown_at(i, Pos::new(c, r)))?;
                write!(out, "</{tag}>").ok()?;
                if out.len() > rune::clipboard::MAX_FORMAT_BYTES {
                    return None;
                }
            }
            out.push_str("</tr>");
        }
        out.push_str("</tbody></table>");
        (out.len() <= rune::clipboard::MAX_FORMAT_BYTES).then_some(out)
    }
}
