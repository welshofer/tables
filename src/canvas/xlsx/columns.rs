//! A worksheet links to a drawing, which links to an editable category chart.

use super::{PACKAGE, REL, forbidden, number_format, rgb, text, xml};
use crate::canvas::{
    Project,
    charts::{self, Chart, ChartKind, legend::Position},
    zipped,
};
use crate::engine::{Format, Pos, Rect, Value, col_name};
use crate::theme::theme;
use std::collections::BTreeMap;
use std::fmt::Write;

const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const MAIN: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";

fn label(s: &str) -> Option<String> {
    if s.trim().is_empty() || s.chars().any(forbidden) || s.encode_utf16().count() > 255 {
        return None;
    }
    Some(xml(s))
}

/// References are the source of truth. The caches let a viewer draw the same
/// chart before calculating the workbook.
fn chart_parts(p: &Project, index: usize, name: &str, limit: usize) -> Option<(String, String)> {
    let c = &p.charts[index];
    let (tag, direction, grouping) = match c.kind {
        ChartKind::Column => ("barChart", "<c:barDir val=\"col\"/>", "clustered"),
        ChartKind::Bar => ("barChart", "<c:barDir val=\"bar\"/>", "clustered"),
        ChartKind::Line => ("lineChart", "", "standard"),
        ChartKind::Area => ("areaChart", "", "standard"),
        _ => return None,
    };
    let r = charts::category_source(p, c)?;
    let i = c.table;
    let t = &p.tables[i];
    let title = label(&p.chart_title(index))?;
    let sheet = xml(&format!("'{}'", name.replace('\'', "''")));
    let (start, end, count) = (r.min.row + 1, r.max.row + 1, r.rows());
    let source = |col: &str| format!("{sheet}!${col}${start}:${col}${end}");
    let words = |at| match p.results.value(i, at) {
        Value::Text(s) => label(&s),
        _ => None,
    };
    let categories = source(&col_name(r.min.col));
    let mut labels = String::new();
    for (k, row) in (r.min.row..=r.max.row).enumerate() {
        let category = words(Pos::new(r.min.col, row))?;
        append!(labels => "<c:pt idx=\"{k}\"><c:v>{category}</c:v></c:pt>");
    }
    let mut out = format!(
        "<c:chartSpace xmlns:c=\"{CHART}\" xmlns:a=\"{MAIN}\"><c:chart>\
         <c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{title}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title>\
         <c:autoTitleDeleted val=\"0\"/><c:plotArea><c:layout/><c:{tag}>\
         {direction}<c:grouping val=\"{grouping}\"/><c:varyColors val=\"0\"/>"
    );
    let theme = theme(false, false);
    for (j, col) in (r.min.col + 1..=r.max.col).enumerate() {
        let header = Pos::new(col, 0);
        if !t.area(header).is_single() {
            return None;
        }
        let heading = words(header)?;
        let letter = col_name(col);
        let values = source(&letter);
        let color = rgb(c.color(&theme, p, i, c.range, col));
        let first = Pos::new(col, r.min.row);
        let mut style = t.sheet.style(first);
        style.format = p.results.format(i, first);
        let code = text(&number_format(style, &p.results.value(i, first))).ok()?;
        let fill = format!("<a:solidFill><a:srgbClr val=\"{color:06X}\"/></a:solidFill>");
        let marks = match c.kind {
            ChartKind::Line => format!(
                "<c:spPr><a:ln w=\"25400\">{fill}</a:ln></c:spPr>\
                 <c:marker><c:symbol val=\"circle\"/><c:size val=\"5\"/>\
                 <c:spPr>{fill}<a:ln>{fill}</a:ln></c:spPr></c:marker>"
            ),
            ChartKind::Area => format!(
                "<c:spPr><a:solidFill><a:srgbClr val=\"{color:06X}\"><a:alpha val=\"40000\"/>\
                 </a:srgbClr></a:solidFill><a:ln w=\"25400\">{fill}</a:ln></c:spPr>"
            ),
            _ => format!("<c:spPr>{fill}</c:spPr><c:invertIfNegative val=\"0\"/>"),
        };
        append!(out => "<c:ser><c:idx val=\"{j}\"/><c:order val=\"{j}\"/>\
            <c:tx><c:strRef><c:f>{sheet}!${letter}$1</c:f><c:strCache><c:ptCount val=\"1\"/>\
            <c:pt idx=\"0\"><c:v>{heading}</c:v></c:pt></c:strCache></c:strRef></c:tx>{marks}\
            <c:cat><c:strRef><c:f>{categories}</c:f><c:strCache><c:ptCount val=\"{count}\"/>{labels}</c:strCache></c:strRef></c:cat>\
            <c:val><c:numRef><c:f>{values}</c:f><c:numCache><c:formatCode>{code}</c:formatCode><c:ptCount val=\"{count}\"/>");
        for (k, row) in (r.min.row..=r.max.row).enumerate() {
            let at = Pos::new(col, row);
            let Value::Num(n) = p.results.value(i, at) else {
                return None;
            };
            if !n.is_finite() || p.results.format(i, at).kind() == Format::Date {
                return None;
            }
            append!(out => "<c:pt idx=\"{k}\"><c:v>{n}</c:v></c:pt>");
        }
        out += "</c:numCache></c:numRef></c:val></c:ser>";
        // A long category list is repeated for each series. Bound that
        // amplification without making an otherwise valid sheet fail to save.
        if out.len() > limit {
            return None;
        }
    }
    let grid = if c.grid_lines {
        "<c:majorGridlines/>"
    } else {
        ""
    };
    if c.kind == ChartKind::Line {
        out += "<c:marker val=\"1\"/><c:smooth val=\"0\"/>";
    }
    // Canvas places the first bar at the top. Reverse the category axis, not the data.
    let (category, value, order, cross) = if c.kind == ChartKind::Bar {
        ("l", "b", "maxMin", "max")
    } else {
        ("b", "l", "minMax", "autoZero")
    };
    append!(out => "<c:axId val=\"1\"/><c:axId val=\"2\"/></c:{tag}>\
        <c:catAx><c:axId val=\"1\"/><c:scaling><c:orientation val=\"{order}\"/></c:scaling>\
        <c:delete val=\"0\"/><c:axPos val=\"{category}\"/><c:tickLblPos val=\"low\"/><c:crossAx val=\"2\"/>\
        <c:crosses val=\"autoZero\"/><c:auto val=\"0\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/></c:catAx>\
        <c:valAx><c:axId val=\"2\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling>\
        <c:delete val=\"0\"/><c:axPos val=\"{value}\"/>{grid}<c:crossAx val=\"1\"/><c:crosses val=\"{cross}\"/>\
        <c:crossBetween val=\"between\"/></c:valAx></c:plotArea>");
    if c.legend {
        let pos = match c.legend_position {
            Position::Top => "t",
            Position::Bottom => "b",
            Position::Right => "r",
        };
        append!(out => "<c:legend><c:legendPos val=\"{pos}\"/><c:overlay val=\"0\"/></c:legend>");
    }
    out += "<c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart></c:chartSpace>";
    if out.len() > limit {
        return None;
    }
    Some((drawing(c, t.cols + 1, &title, r), out))
}

fn drawing(c: &Chart, col: u32, title: &str, data: Rect) -> String {
    // DrawingML uses 12,700 English Metric Units per point.
    let [w, h] = c.size.map(|v| (v * 12_700.0).round() as u64);
    let categories = Rect::new(data.min, Pos::new(data.min.col, data.max.row));
    let amounts = Rect::new(Pos::new(data.min.col + 1, data.min.row), data.max);
    let kind = c.kind.title().to_ascii_lowercase();
    format!(
        "<xdr:wsDr xmlns:xdr=\"{DRAWING}\" xmlns:a=\"{MAIN}\" xmlns:c=\"{CHART}\" xmlns:r=\"{REL}\">\
         <xdr:oneCellAnchor><xdr:from><xdr:col>{col}</xdr:col><xdr:colOff>0</xdr:colOff>\
         <xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx=\"{w}\" cy=\"{h}\"/>\
         <xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id=\"2\" name=\"{title}\" \
         descr=\"{title}: {kind} with categories in {categories} and values in {amounts}.\"/>\
         <xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
         <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>\
         <a:graphic><a:graphicData uri=\"{CHART}\"><c:chart r:id=\"rId1\"/></a:graphicData></a:graphic>\
         </xdr:graphicFrame><xdr:clientData/></xdr:oneCellAnchor></xdr:wsDr>"
    )
}

fn relationship(kind: &str, path: &str) -> String {
    format!(
        "<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/{kind}\" Target=\"../{path}\"/></Relationships>"
    )
}

/// One slot beside each table. Only reserve it once a complete chart fits.
pub(super) fn write(
    p: &Project,
    names: &[String],
    parts: &mut Vec<(String, String)>,
    types: &mut String,
) -> BTreeMap<usize, ChartKind> {
    let mut included = BTreeMap::new();
    let mut remaining = zipped::MAX_BYTES;
    for (index, c) in p.charts.iter().enumerate() {
        let i = c.table;
        if included.contains_key(&i) || i >= names.len() {
            continue;
        }
        let limit = remaining.min(zipped::MAX_PART);
        let Some((drawing, chart)) = chart_parts(p, index, &names[i], limit) else {
            continue;
        };
        remaining -= chart.len();
        included.insert(i, c.kind);
        let id = i + 1;
        let frame = format!("drawings/drawing{id}.xml");
        let plot = format!("charts/chart{id}.xml");
        parts.push((
            format!("xl/worksheets/_rels/sheet{id}.xml.rels"),
            relationship("drawing", &frame),
        ));
        parts.push((format!("xl/{frame}"), drawing));
        parts.push((
            format!("xl/drawings/_rels/drawing{id}.xml.rels"),
            relationship("chart", &plot),
        ));
        parts.push((format!("xl/{plot}"), chart));
        append!(types => "<Override PartName=\"/xl/{frame}\" ContentType=\"application/vnd.openxmlformats-officedocument.drawing+xml\"/>\
            <Override PartName=\"/xl/{plot}\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>");
    }
    included
}
