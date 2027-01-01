//! Excel styles projected onto the formats and colors the canvas can display.

use super::{
    xlsx::Report,
    xlsx_parts::{self, BAD, Read, integer, required, yes},
    xml::Element,
};
use crate::engine::borders::{Border, Line};
use crate::engine::{HAlign, Style, Tint, VAlign, sheet::TEXT_SIZE};
use std::collections::BTreeMap;

const THEME: [u32; 12] = [
    0xffffff, 0x000000, 0xe7e6e6, 0x44546a, 0x4472c4, 0xed7d31, 0xa5a5a5, 0xffc000, 0x5b9bd5,
    0x70ad47, 0x0563c1, 0x954f72,
];
const INDEXED: [u32; 64] = [
    0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0xffff00, 0xff00ff, 0x00ffff, 0, 0xffffff, 0xff0000,
    0x00ff00, 0x0000ff, 0xffff00, 0xff00ff, 0x00ffff, 0x800000, 0x008000, 0x000080, 0x808000,
    0x800080, 0x008080, 0xc0c0c0, 0x808080, 0x9999ff, 0x993366, 0xffffcc, 0xccffff, 0x660066,
    0xff8080, 0x0066cc, 0xccccff, 0x000080, 0xff00ff, 0xffff00, 0x00ffff, 0x800080, 0x800000,
    0x008080, 0x0000ff, 0x00ccff, 0xccffff, 0xccffcc, 0xffff99, 0x99ccff, 0xff99cc, 0xcc99ff,
    0xffcc99, 0x3366ff, 0x33cccc, 0x99cc00, 0xffcc00, 0xff9900, 0xff6600, 0x666699, 0x969696,
    0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333,
];
fn rgb(raw: &str) -> Read<u32> {
    if !matches!(raw.len(), 6 | 8) || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    let raw = if raw.len() == 8 { &raw[2..] } else { raw };
    if raw.len() != 6 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    u32::from_str_radix(raw, 16).map_err(|_| BAD)
}
struct Colors {
    theme: [u32; 12],
    indexed: [u32; 64],
    known: BTreeMap<u32, Tint>,
}
impl Colors {
    fn new(root: &Element, theme: Option<&Element>) -> Read<Self> {
        let mut out = Self {
            theme: THEME,
            indexed: INDEXED,
            known: BTreeMap::new(),
        };
        if let Some(scheme) = theme
            .and_then(|t| t.first("themeElements"))
            .and_then(|t| t.first("clrScheme"))
        {
            for (i, name) in [
                "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5",
                "accent6", "hlink", "folHlink",
            ]
            .iter()
            .enumerate()
            {
                let Some(e) = scheme.first(name) else {
                    continue;
                };
                if let Some(c) = e
                    .first("srgbClr")
                    .and_then(|c| c.attr("val"))
                    .or_else(|| e.first("sysClr").and_then(|c| c.attr("lastClr")))
                {
                    out.theme[i] = rgb(c)?;
                }
            }
        }
        if let Some(colors) = root.first("colors").and_then(|e| e.first("indexedColors")) {
            let all: Vec<_> = colors.all("rgbColor").collect();
            if all.len() > 64 {
                return Err(BAD);
            }
            for (i, e) in all.iter().enumerate() {
                out.indexed[i] = rgb(required(e, "rgb")?)?;
            }
        }
        Ok(out)
    }
    fn rgb(&self, e: Option<&Element>) -> Read<Option<u32>> {
        let Some(e) = e else {
            return Ok(None);
        };
        let base = if let Some(raw) = e.attr("rgb") {
            rgb(raw)?
        } else if e.attr("theme").is_some() {
            *self
                .theme
                .get(integer(e, "theme", 0)? as usize)
                .ok_or(BAD)?
        } else if e.attr("indexed").is_some() {
            match integer(e, "indexed", 0)? {
                64 => 0,
                65 => 0xffffff,
                i => *self.indexed.get(i as usize).ok_or(BAD)?,
            }
        } else {
            return Ok(None);
        };
        let tint: f64 = e
            .attr("tint")
            .map_or(Ok(0.0), |t| t.parse().map_err(|_| BAD))?;
        if !tint.is_finite() || !(-1.0..=1.0).contains(&tint) {
            return Err(BAD);
        }
        let mut color = 0;
        for shift in [16, 8, 0] {
            let channel = f64::from((base >> shift) & 255);
            let channel = if tint < 0.0 {
                channel * (1.0 + tint)
            } else {
                channel + (255.0 - channel) * tint
            };
            color |= (channel.round() as u32) << shift;
        }
        Ok(Some(color))
    }

    fn color(&mut self, e: Option<&Element>) -> Read<Option<Tint>> {
        Ok(self.rgb(e)?.map(|color| self.nearest(color)))
    }

    fn nearest(&mut self, color: u32) -> Tint {
        *self.known.entry(color).or_insert_with(|| {
            let distance = |t: &Tint| {
                let other = t.fixed().unwrap_or_default();
                [16, 8, 0]
                    .iter()
                    .map(|s| {
                        let d = ((color >> s) & 255) as i64 - ((other >> s) & 255) as i64;
                        d * d
                    })
                    .sum::<i64>()
            };
            Tint::shades()
                .chain([Tint::Black, Tint::White])
                .min_by_key(distance)
                .unwrap_or(Tint::Black)
        })
    }

    fn border(&mut self, e: &Element) -> Read<([Option<Border>; 4], bool)> {
        let mut sides = [None; 4];
        let mut omitted = false;
        for edge in &e.children {
            let (line, weight) = match edge.attr("style") {
                None | Some("none") => continue,
                Some("thin") => (Line::Thin, 2),
                Some("thick") => (Line::Thick, 3),
                Some("dashed") => (Line::Dashed, 1),
                _ => {
                    omitted = true;
                    continue;
                }
            };
            let side = match edge.name.rsplit(':').next() {
                Some("top") => 0,
                Some("right" | "end") => 1,
                Some("bottom") => 2,
                Some("left" | "start") => 3,
                _ => {
                    omitted = true;
                    continue;
                }
            };
            let rgb = self.rgb(edge.first("color"))?.unwrap_or(0);
            let color = Tint::ALL
                .into_iter()
                .find(|&t| crate::theme::on_paper(t).1 == rgb)
                .unwrap_or_else(|| self.nearest(rgb));
            // Excel has no edit order. Prefer the stronger line, then the cell above or left.
            let order = weight * 2 + u64::from(matches!(side, 1 | 2));
            sides[side] = Some(Border { line, color, order });
        }
        Ok((sides, omitted))
    }
}
fn on(e: &Element, tag: &str) -> bool {
    e.first(tag)
        .is_some_and(|v| v.attr("val").is_none_or(|v| yes(Some(v))))
}

pub(super) fn styles(
    root: &Element,
    theme: Option<&Element>,
    report: &mut Report,
) -> Read<Vec<Style>> {
    for kind in ["cellXfs", "cellStyleXfs"] {
        if let Some(all) = root.first(kind) {
            if all.all("xf").count() > 60_000 {
                return Err(BAD);
            }
            for a in all.all("xf").filter_map(|e| e.first("alignment")) {
                if a.attrs.iter().any(|(k, v)| k.len() > 64 || v.len() > 128) {
                    return Err(BAD);
                }
            }
        }
    }
    let mut colors = Colors::new(root, theme)?;
    let mut fonts = vec![];
    for f in root.first("fonts").into_iter().flat_map(|e| e.all("font")) {
        if fonts.len() >= 512 {
            return Err(BAD);
        }
        let size = f
            .first("sz")
            .and_then(|e| e.attr("val"))
            .map(|s| s.parse::<f64>().map_err(|_| BAD))
            .transpose()?;
        if size.is_some_and(|n| !n.is_finite() || n <= 0.0) {
            return Err(BAD);
        }
        let size = size
            .map(|n| n.round().clamp(6.0, 96.0) as u8)
            .filter(|n| *n != TEXT_SIZE);
        fonts.push(Style {
            bold: on(f, "b"),
            italic: on(f, "i"),
            strike: on(f, "strike"),
            underline: f.first("u").is_some_and(|e| e.attr("val") != Some("none")),
            size,
            color: colors.color(f.first("color"))?,
            ..Default::default()
        });
    }
    if fonts.is_empty() {
        fonts.push(Style::default());
    }
    let mut fills = vec![];
    for f in root.first("fills").into_iter().flat_map(|e| e.all("fill")) {
        if fills.len() >= 256 {
            return Err(BAD);
        }
        fills.push(match f.first("patternFill") {
            Some(p) if p.attr("patternType") == Some("solid") => {
                colors.color(p.first("fgColor"))?
            }
            _ => None,
        });
    }
    if fills.is_empty() {
        fills.push(None);
    }
    let mut borders = vec![];
    for e in root
        .first("borders")
        .into_iter()
        .flat_map(|b| b.all("border"))
    {
        if borders.len() >= 60_000 {
            return Err(BAD);
        }
        borders.push(colors.border(e)?);
    }
    if borders.is_empty() {
        borders.push(([None; 4], false));
    }
    let mut effective = root.clone();
    let bases: Vec<_> = root
        .first("cellStyleXfs")
        .into_iter()
        .flat_map(|e| e.all("xf"))
        .collect();
    let cell_xfs = effective
        .children
        .iter_mut()
        .find(|e| e.named("cellXfs"))
        .ok_or(BAD)?;
    for e in cell_xfs.children.iter_mut().filter(|e| e.named("xf")) {
        let base = bases.get(integer(e, "xfId", 0)? as usize);
        if e.attr("xfId").is_some() && base.is_none() {
            return Err(BAD);
        }
        if let Some(base) = base {
            for (key, apply) in [
                ("fontId", "applyFont"),
                ("fillId", "applyFill"),
                ("borderId", "applyBorder"),
                ("numFmtId", "applyNumberFormat"),
            ] {
                if e.attr(key).is_none() || matches!(e.attr(apply), Some("0" | "false")) {
                    e.attrs
                        .insert(key.into(), base.attr(key).unwrap_or("0").into());
                }
            }
            if e.first("alignment").is_none()
                || matches!(e.attr("applyAlignment"), Some("0" | "false"))
            {
                e.children.retain(|c| !c.named("alignment"));
                e.children
                    .extend(base.first("alignment").map(Element::attrs_only));
            }
        } else if matches!(e.attr("applyBorder"), Some("0" | "false")) {
            e.attrs.remove("borderId");
        }
    }
    let mut out = xlsx_parts::formats(&effective)?;
    let cell_xfs = effective.first("cellXfs").ok_or(BAD)?;
    for (st, e) in out.iter_mut().zip(cell_xfs.all("xf")) {
        let font = *fonts.get(integer(e, "fontId", 0)? as usize).ok_or(BAD)?;
        let format = st.format;
        *st = font;
        st.format = format;
        st.fill = *fills.get(integer(e, "fillId", 0)? as usize).ok_or(BAD)?;
        let &(sides, omitted) = borders
            .get(integer(e, "borderId", 0)? as usize)
            .ok_or(BAD)?;
        st.borders = sides;
        if omitted {
            report.omit("Unsupported border styles", 1);
        }
        if st.fill.is_none() && st.color == Some(Tint::Black) {
            st.color = None;
        }
        st.valign = Some(VAlign::Bottom);
        if let Some(a) = e.first("alignment") {
            st.align = match a.attr("horizontal") {
                Some("left") => Some(HAlign::Left),
                Some("center" | "centerContinuous") => Some(HAlign::Center),
                Some("right") => Some(HAlign::Right),
                _ => None,
            };
            st.valign = match a.attr("vertical") {
                Some("top") => Some(VAlign::Top),
                Some("center") => Some(VAlign::Middle),
                _ => Some(VAlign::Bottom),
            };
            st.wrap = yes(a.attr("wrapText"));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::xml;
    use super::*;
    use crate::engine::{Format, Value};

    fn styles(root: &Element, theme: Option<&Element>) -> Read<Vec<Style>> {
        super::styles(root, theme, &mut Report::default())
    }

    const NAMED: &str = "<styleSheet><fonts><font/><font><b/><sz val='18'/><color theme='4'/></font></fonts><fills><fill/><fill><patternFill patternType='solid'><fgColor rgb='FF000000'/></patternFill></fill></fills><cellStyleXfs><xf numFmtId='14' fontId='1' fillId='1'><alignment horizontal='right' wrapText='1'/></xf></cellStyleXfs><cellXfs><xf xfId='0' fontId='0' fillId='0' numFmtId='0' applyFont='false' applyFill='0' applyNumberFormat='0'/></cellXfs></styleSheet>";

    #[test]
    fn excel_borders_inherit_named_styles_and_report_unsupported_edges() {
        let raw = r#"<styleSheet>
            <borders><border/><border><top style="dashed"><color theme="4"/></top>
            <diagonal style="thin"/></border></borders>
            <cellStyleXfs><xf borderId="1"/></cellStyleXfs>
            <cellXfs><xf xfId="0" borderId="0" numFmtId="10" applyBorder="0"/>
            <xf xfId="0" borderId="0" applyBorder="1"/></cellXfs></styleSheet>"#;
        let mut report = Report::default();
        let root = xml::read(raw.as_bytes()).unwrap();
        let looks = super::styles(&root, None, &mut report).unwrap();
        let top = looks[0].borders[0].unwrap();
        assert_eq!(top.line, Line::Dashed);
        assert_ne!(top.color, Tint::Black);
        assert_eq!(looks[0].format.kind(), Format::Percent);
        assert_eq!(looks[1].borders, [None; 4]);
        assert!(report.details().contains("Unsupported border styles"));
        let bad = raw.replace("borderId=\"1\"", "borderId=\"5\"");
        assert!(styles(&xml::read(bad.as_bytes()).unwrap(), None).is_err());
    }

    #[test]
    fn excel_looks_named_styles_and_custom_themes_keep_date_meaning() {
        let root = xml::read(NAMED.as_bytes()).unwrap();
        let theme = xml::read(b"<theme><themeElements><clrScheme><accent1><srgbClr val='FFFFFF'/></accent1></clrScheme></themeElements></theme>").unwrap();
        let st = styles(&root, Some(&theme)).unwrap()[0];
        assert!(st.bold && st.wrap);
        assert_eq!(
            (st.color, st.fill, st.align),
            (Some(Tint::White), Some(Tint::Black), Some(HAlign::Right))
        );
        assert_eq!(st.format.kind(), Format::Date);
        let e = xml::read(b"<c><v>1</v></c>").unwrap();
        assert_eq!(
            xlsx_parts::value(&e, &[], st, false).unwrap(),
            Some(Value::num(2.0))
        );
    }

    #[test]
    fn excel_looks_default_text_uses_adaptive_ink_without_changing_filled_cells() {
        let raw = "<styleSheet><fonts><font><color theme='1'/></font></fonts><fills><fill/><fill><patternFill patternType='solid'><fgColor rgb='FFFFFFFF'/></patternFill></fill></fills><cellXfs><xf/><xf fillId='1'/></cellXfs></styleSheet>";
        let out = styles(&xml::read(raw.as_bytes()).unwrap(), None).unwrap();
        assert_eq!((out[0].color, out[0].fill), (None, None));
        assert_eq!(
            (out[1].color, out[1].fill),
            (Some(Tint::Black), Some(Tint::White))
        );
    }

    #[test]
    fn excel_looks_explicit_localized_money_is_not_changed_to_dollars() {
        let raw = "<styleSheet><numFmts><numFmt numFmtId='7' formatCode='€#,##0.00'/><numFmt numFmtId='42' formatCode='£#,##0.00'/></numFmts><cellXfs><xf numFmtId='7'/><xf numFmtId='42'/></cellXfs></styleSheet>";
        let out = styles(&xml::read(raw.as_bytes()).unwrap(), None).unwrap();
        for (st, want) in out.iter().zip(["€5.00", "£5.00"]) {
            assert_eq!(
                crate::engine::value::display(&Value::num(5.0), st.format, None),
                want
            );
        }
    }

    #[test]
    fn excel_looks_refuse_damaged_styles_and_preserve_builtin_number_formats() {
        for (old, new) in [
            ("val='18'", "val='NaN'"),
            ("fontId='1'", "fontId='8'"),
            ("FF000000", "🍵abcde"),
            ("theme='4'", "theme='99'"),
        ] {
            let e = xml::read(NAMED.replace(old, new).as_bytes()).unwrap();
            assert!(styles(&e, None).is_err());
        }
        for (id, kind) in [
            (7, Format::Currency),
            (11, Format::Number),
            (12, Format::Number),
            (41, Format::Number),
            (44, Format::Currency),
            (48, Format::Number),
        ] {
            let e = xml::read(
                format!("<styleSheet><cellXfs><xf numFmtId='{id}'/></cellXfs></styleSheet>")
                    .as_bytes(),
            )
            .unwrap();
            assert_eq!(styles(&e, None).unwrap()[0].format.kind(), kind);
        }
        let long = NAMED.replace(
            "horizontal='right'",
            &format!("horizontal='{}'", "x".repeat(129)),
        );
        assert!(styles(&xml::read(long.as_bytes()).unwrap(), None).is_err());
    }
}
